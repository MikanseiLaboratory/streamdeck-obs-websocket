use obs_websocket::{Client, Event};
use obs_websocket_core::requests::{
    CreateRecordChapter, GetCurrentSceneTransitionResponse, GetInputAudioBalance,
    GetInputAudioMonitorType, GetInputAudioSyncOffset, GetInputList, GetInputMute, GetInputVolume,
    GetMediaInputStatus, GetOutputStatus, GetSceneItemEnabled, GetSceneItemList, GetSceneList,
    GetSourceFilter, GetSourceFilterList, OffsetMediaInputCursor, OpenSourceProjector,
    OpenVideoMixProjector, PressInputPropertiesButton, SaveSourceScreenshot,
    SetCurrentPreviewScene, SetCurrentProfile, SetCurrentProgramScene, SetCurrentSceneCollection,
    SetCurrentSceneTransition, SetCurrentSceneTransitionDuration,
    SetCurrentSceneTransitionSettings, SetInputAudioBalance, SetInputAudioMonitorType,
    SetInputAudioSyncOffset, SetInputMute, SetInputVolume, SetSceneItemEnabled,
    SetSourceFilterEnabled, SetStudioModeEnabled, StopOutput, ToggleInputMute, ToggleOutput,
    TriggerHotkeyByKeySequence, TriggerHotkeyByName, TriggerMediaInputAction,
};
use obs_websocket_core::types::KeyModifiers;
use obs_websocket_core::ObsMediaInputAction;
use serde_json::{json, Value};

use crate::contracts::{ActionParams, SceneOutput};
use crate::kind::{ActionKind, PressKind};
use crate::render::SegmentState;
use obs_pool::RawCall;

const MEDIA_PLAYING: &str = "OBS_MEDIA_STATE_PLAYING";
const MEDIA_PAUSED: &str = "OBS_MEDIA_STATE_PAUSED";
const MEDIA_BUFFERING: &str = "OBS_MEDIA_STATE_BUFFERING";
const MEDIA_OPENING: &str = "OBS_MEDIA_STATE_OPENING";
const MONITOR_NONE: &str = "OBS_MONITORING_TYPE_NONE";
const MONITOR_ONLY: &str = "OBS_MONITORING_TYPE_MONITOR_ONLY";
const MONITOR_BOTH: &str = "OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT";

type ObsResult<T> = Result<T, String>;

pub struct RotateOutcome {
    pub title: String,
    pub indicator: u8,
    pub tbar_position: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct LiveLabel {
    pub text: String,
    pub indicator: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct TransitionDetails {
    pub transition_name: String,
    pub transition_kind: String,
    pub transition_fixed: bool,
    pub transition_configurable: bool,
    pub transition_settings: Value,
}

pub enum TransitionSettingsResult {
    Current(TransitionDetails),
    NotCurrent { transition: String, current: String },
}

pub async fn execute(
    pool: &obs_pool::ObsPool,
    instance_id: &str,
    kind: ActionKind,
    client: &Client,
    params: &ActionParams,
    scene_output: SceneOutput,
    press: PressKind,
) -> ObsResult<SegmentState> {
    match kind {
        ActionKind::Stream => stream(client, press).await,
        ActionKind::Record => record(client, press).await,
        ActionKind::RecordPause => record_pause(client, press).await,
        ActionKind::Replay => replay(client, press).await,
        ActionKind::SaveReplay => {
            client.outputs().save_replay_buffer().await.map_err(text)?;
            Ok(SegmentState::Neutral)
        }
        ActionKind::VirtualCam => virtual_cam(client, press).await,
        ActionKind::StudioMode => studio(client, press).await,
        ActionKind::StudioTransition => studio_transition(client, params).await,
        ActionKind::Scene => scene(client, params, scene_output, press).await,
        ActionKind::Source => source(client, params, press).await,
        ActionKind::Mute => mute(client, params, press).await,
        ActionKind::Filter => filter(client, params, press).await,
        ActionKind::Collection => collection(client, params).await,
        ActionKind::Profile => profile(client, params).await,
        ActionKind::Screenshot => screenshot(client, params).await,
        ActionKind::Hotkey => hotkey(client, params).await,
        ActionKind::RefreshBrowser => {
            press_button(client, &params.input_name, "refreshnocache").await?;
            Ok(SegmentState::Neutral)
        }
        ActionKind::RefreshCapture => {
            press_button(client, &params.input_name, "activate").await?;
            Ok(SegmentState::Neutral)
        }
        ActionKind::Chapter => {
            let mut request = CreateRecordChapter::new();
            if let Some(name) = blank(&params.chapter_name) {
                request = request.chapter_name(name);
            }
            client
                .record()
                .create_record_chapter(&request)
                .await
                .map_err(text)?;
            Ok(SegmentState::Neutral)
        }
        ActionKind::Media => media(client, params).await,
        ActionKind::Stats => Ok(SegmentState::Neutral),
        ActionKind::Volume => Ok(SegmentState::Neutral),
        ActionKind::Raw => raw_request(pool, instance_id, params).await,
        ActionKind::RawBatch => raw_batch(pool, instance_id, params).await,
        ActionKind::SplitRecord => {
            client.record().split_record_file().await.map_err(text)?;
            Ok(SegmentState::Neutral)
        }
        ActionKind::Transition => set_transition(client, params).await,
        ActionKind::Projector => open_projector(client, params).await,
        ActionKind::Output => output(client, params, press).await,
        ActionKind::Monitor => monitor(client, params, press).await,
        ActionKind::Tbar
        | ActionKind::TransitionDuration
        | ActionKind::MediaJog
        | ActionKind::Balance
        | ActionKind::SyncOffset => Ok(SegmentState::Neutral),
    }
}

pub async fn fetch_state(
    kind: ActionKind,
    client: &Client,
    params: &ActionParams,
    scene_output: SceneOutput,
) -> ObsResult<SegmentState> {
    match kind {
        ActionKind::Stream => {
            let status = client.stream().get_stream_status().await.map_err(text)?;
            Ok(if status.output_reconnecting {
                SegmentState::Intermediate
            } else if status.output_active {
                SegmentState::Active
            } else {
                SegmentState::Inactive
            })
        }
        ActionKind::Record => {
            let status = client.record().get_record_status().await.map_err(text)?;
            Ok(output_flag(status.output_active, status.output_paused))
        }
        ActionKind::RecordPause => {
            let status = client.record().get_record_status().await.map_err(text)?;
            Ok(if !status.output_active {
                SegmentState::Inactive
            } else if status.output_paused {
                SegmentState::Active
            } else {
                SegmentState::Intermediate
            })
        }
        ActionKind::Replay => {
            let status = client
                .outputs()
                .get_replay_buffer_status()
                .await
                .map_err(text)?;
            Ok(flag(status.output_active))
        }
        ActionKind::VirtualCam => {
            let status = client
                .outputs()
                .get_virtual_cam_status()
                .await
                .map_err(text)?;
            Ok(flag(status.output_active))
        }
        ActionKind::StudioMode => {
            let enabled = client.ui().get_studio_mode_enabled().await.map_err(text)?;
            Ok(flag(enabled.studio_mode_enabled))
        }
        ActionKind::Scene => scene_state(client, params, scene_output).await,
        ActionKind::Source => {
            let Some(item_id) = find_item(client, &params.scene_name, &params.source_name).await?
            else {
                return Ok(SegmentState::Inactive);
            };
            let enabled = client
                .scene_items()
                .get_scene_item_enabled(
                    &GetSceneItemEnabled::new(item_id).scene_name(&params.scene_name),
                )
                .await
                .map_err(text)?
                .scene_item_enabled;
            Ok(flag(enabled))
        }
        ActionKind::Mute => {
            let muted = client
                .inputs()
                .get_input_mute(&GetInputMute::new().input_name(&params.input_name))
                .await
                .map_err(text)?
                .input_muted;
            Ok(flag(muted))
        }
        ActionKind::Filter => {
            let filter = client
                .filters()
                .get_source_filter(
                    &GetSourceFilter::new(&params.filter_name).source_name(&params.source_name),
                )
                .await
                .map_err(text)?;
            Ok(flag(filter.filter_enabled))
        }
        ActionKind::Collection => {
            let current = client
                .config()
                .get_scene_collection_list()
                .await
                .map_err(text)?;
            Ok(flag(
                current.current_scene_collection_name == params.collection_name
                    && !params.collection_name.is_empty(),
            ))
        }
        ActionKind::Profile => {
            let current = client.config().get_profile_list().await.map_err(text)?;
            Ok(flag(
                current.current_profile_name == params.profile_name
                    && !params.profile_name.is_empty(),
            ))
        }
        ActionKind::Media => {
            let status = client
                .media_inputs()
                .get_media_input_status(&GetMediaInputStatus::new().input_name(&params.input_name))
                .await
                .map_err(text)?;
            Ok(match status.media_state.as_str() {
                MEDIA_PLAYING => SegmentState::Active,
                MEDIA_PAUSED | MEDIA_BUFFERING | MEDIA_OPENING => SegmentState::Intermediate,
                _ => SegmentState::Inactive,
            })
        }
        ActionKind::Stats | ActionKind::Volume => Ok(SegmentState::Neutral),
        ActionKind::Transition => {
            if params.transition_name.is_empty() {
                return Ok(SegmentState::Inactive);
            }
            let current = client
                .transitions()
                .get_current_scene_transition()
                .await
                .map_err(text)?;
            Ok(flag(current.transition_name == params.transition_name))
        }
        ActionKind::Output => {
            if params.output_name.is_empty() {
                return Ok(SegmentState::Inactive);
            }
            let status = client
                .outputs()
                .get_output_status(&GetOutputStatus::new(&params.output_name))
                .await
                .map_err(text)?;
            Ok(if status.output_reconnecting {
                SegmentState::Intermediate
            } else {
                flag(status.output_active)
            })
        }
        ActionKind::Monitor => {
            let current = client
                .inputs()
                .get_input_audio_monitor_type(
                    &GetInputAudioMonitorType::new().input_name(&params.input_name),
                )
                .await
                .map_err(text)?
                .monitor_type;
            Ok(if current == monitor_obs_type(params) {
                SegmentState::Active
            } else if current == MONITOR_NONE {
                SegmentState::Inactive
            } else {
                SegmentState::Intermediate
            })
        }
        _ => Ok(SegmentState::Neutral),
    }
}

/// Whether an OBS event can change what this key should display.
///
/// The caller refetches state so private event fields never have to be matched.
pub fn event_affects(kind: ActionKind, scene_output: SceneOutput, event: &Event) -> bool {
    match event {
        Event::StreamStateChanged(_) => kind == ActionKind::Stream,
        Event::RecordStateChanged(_) => {
            matches!(kind, ActionKind::Record | ActionKind::RecordPause)
        }
        Event::ReplayBufferStateChanged(_) => kind == ActionKind::Replay,
        Event::VirtualcamStateChanged(_) => kind == ActionKind::VirtualCam,
        Event::StudioModeStateChanged(_) => {
            kind == ActionKind::StudioMode
                || kind == ActionKind::Tbar
                || (kind == ActionKind::Scene && follows_preview(scene_output))
        }
        Event::CurrentProgramSceneChanged(_) => {
            kind == ActionKind::Scene
                && matches!(scene_output, SceneOutput::Program | SceneOutput::Both)
        }
        Event::CurrentPreviewSceneChanged(_) => {
            kind == ActionKind::Scene && follows_preview(scene_output)
        }
        Event::SceneNameChanged(_) => kind == ActionKind::Scene,
        Event::SceneItemEnableStateChanged(_) | Event::SceneItemRemoved(_) => {
            kind == ActionKind::Source
        }
        Event::InputMuteStateChanged(_) | Event::InputRemoved(_) => {
            matches!(kind, ActionKind::Mute | ActionKind::Volume)
        }
        Event::SourceFilterEnableStateChanged(_) | Event::SourceFilterRemoved(_) => {
            kind == ActionKind::Filter
        }
        Event::CurrentSceneCollectionChanged(_) | Event::CurrentProfileChanged(_) => {
            matches!(
                kind,
                ActionKind::Scene
                    | ActionKind::Source
                    | ActionKind::Mute
                    | ActionKind::Filter
                    | ActionKind::Media
                    | ActionKind::Collection
                    | ActionKind::Profile
                    | ActionKind::Transition
                    | ActionKind::Output
                    | ActionKind::Monitor
                    | ActionKind::MediaJog
                    | ActionKind::Balance
                    | ActionKind::SyncOffset
                    | ActionKind::Projector
            )
        }
        Event::MediaInputPlaybackStarted(_)
        | Event::MediaInputPlaybackEnded(_)
        | Event::MediaInputActionTriggered(_) => {
            matches!(kind, ActionKind::Media | ActionKind::MediaJog)
        }
        Event::InputVolumeChanged(_) => kind == ActionKind::Volume,
        Event::CurrentSceneTransitionChanged(_) => {
            matches!(
                kind,
                ActionKind::Transition | ActionKind::TransitionDuration
            )
        }
        Event::CurrentSceneTransitionDurationChanged(_) => kind == ActionKind::TransitionDuration,
        Event::SceneTransitionEnded(_) => kind == ActionKind::Tbar,
        Event::InputAudioMonitorTypeChanged(_) => kind == ActionKind::Monitor,
        Event::InputAudioBalanceChanged(_) => kind == ActionKind::Balance,
        Event::InputAudioSyncOffsetChanged(_) => kind == ActionKind::SyncOffset,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogRefresh {
    None,
    Resource(&'static str),
    All,
}

pub fn catalog_refresh_for(event: &Event) -> CatalogRefresh {
    match event {
        Event::SceneCreated(_)
        | Event::SceneRemoved(_)
        | Event::SceneNameChanged(_)
        | Event::SceneListChanged(_) => CatalogRefresh::Resource("scenes"),
        Event::InputCreated(_) | Event::InputRemoved(_) | Event::InputNameChanged(_) => {
            CatalogRefresh::Resource("inputs")
        }
        Event::SourceFilterCreated(_)
        | Event::SourceFilterRemoved(_)
        | Event::SourceFilterNameChanged(_)
        | Event::SourceFilterListReindexed(_) => CatalogRefresh::Resource("filters"),
        Event::SceneItemCreated(_)
        | Event::SceneItemRemoved(_)
        | Event::SceneItemListReindexed(_) => CatalogRefresh::Resource("sceneItems"),
        Event::SceneCollectionListChanged(_) => CatalogRefresh::Resource("collections"),
        Event::ProfileListChanged(_) => CatalogRefresh::Resource("profiles"),
        Event::CurrentSceneCollectionChanged(_) => CatalogRefresh::All,
        _ => CatalogRefresh::None,
    }
}

fn follows_preview(scene_output: SceneOutput) -> bool {
    matches!(scene_output, SceneOutput::Preview | SceneOutput::Both)
}

pub async fn stat_line(client: &Client, params: &ActionParams) -> ObsResult<String> {
    let stats = client.general().get_stats().await.map_err(text)?;
    let line = match params.stat.as_str() {
        "cpu" => format!("CPU {:.0}%", stats.cpu_usage),
        "memory" => format!("{:.0} MB", stats.memory_usage),
        "dropped" => format!("drop {}", stats.output_skipped_frames),
        _ => format!("{:.1} fps", stats.active_fps),
    };
    Ok(line)
}

pub async fn volume_title(client: &Client, params: &ActionParams) -> ObsResult<String> {
    let db = current_volume_db(client, params).await?;
    Ok(format!("{db:.1} dB"))
}

async fn current_volume_db(client: &Client, params: &ActionParams) -> ObsResult<f64> {
    Ok(client
        .inputs()
        .get_input_volume(&GetInputVolume::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_volume_db)
}

pub async fn adjust_volume(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
) -> ObsResult<String> {
    let current = client
        .inputs()
        .get_input_volume(&GetInputVolume::new().input_name(&params.input_name))
        .await
        .map_err(text)?;
    let step = f64::from(if params.step_db == 0.0 {
        1.0
    } else {
        params.step_db
    });
    let next = (current.input_volume_db + f64::from(ticks) * step).clamp(-96.0, 26.0);
    client
        .inputs()
        .set_input_volume(
            &SetInputVolume::new()
                .input_name(&params.input_name)
                .input_volume_db(next),
        )
        .await
        .map_err(text)?;
    Ok(format!("{next:.1} dB"))
}

pub async fn live_title(
    kind: ActionKind,
    client: &Client,
    params: &ActionParams,
    tbar_position: Option<f64>,
) -> ObsResult<Option<LiveLabel>> {
    match kind {
        ActionKind::Stats => Ok(Some(LiveLabel {
            text: stat_line(client, params).await?,
            indicator: None,
        })),
        ActionKind::Volume => {
            let db = current_volume_db(client, params).await?;
            Ok(Some(LiveLabel {
                text: format!("{db:.1} dB"),
                indicator: Some(volume_indicator(db)),
            }))
        }
        ActionKind::Tbar => {
            let position = tbar_position.unwrap_or(0.0);
            Ok(Some(LiveLabel {
                text: tbar_title(position),
                indicator: Some(tbar_indicator(position)),
            }))
        }
        ActionKind::TransitionDuration => {
            let ms = current_transition_ms(client).await?;
            Ok(Some(LiveLabel {
                text: format!("{ms} ms"),
                indicator: Some(duration_indicator(ms)),
            }))
        }
        ActionKind::MediaJog => Ok(Some(media_label(client, params).await?)),
        ActionKind::Balance => {
            let value = current_balance(client, params).await?;
            Ok(Some(LiveLabel {
                text: format_balance(value),
                indicator: Some(balance_indicator(value)),
            }))
        }
        ActionKind::SyncOffset => {
            let ms = current_sync_offset(client, params).await?;
            Ok(Some(LiveLabel {
                text: format_sync_offset(ms),
                indicator: Some(sync_indicator(ms)),
            }))
        }
        _ => Ok(None),
    }
}

pub async fn rotate(
    kind: ActionKind,
    client: &Client,
    params: &ActionParams,
    ticks: i32,
    tbar_position: Option<f64>,
) -> ObsResult<RotateOutcome> {
    match kind {
        ActionKind::Volume => {
            let title = adjust_volume(client, params, ticks).await?;
            let db = current_volume_db(client, params).await?;
            Ok(RotateOutcome {
                title,
                indicator: volume_indicator(db),
                tbar_position: None,
            })
        }
        ActionKind::Tbar => rotate_tbar(client, params, ticks, tbar_position).await,
        ActionKind::TransitionDuration => rotate_duration(client, params, ticks).await,
        ActionKind::MediaJog => rotate_media(client, params, ticks).await,
        ActionKind::Balance => rotate_balance(client, params, ticks).await,
        ActionKind::SyncOffset => rotate_sync_offset(client, params, ticks).await,
        _ => Err("this action does not rotate".into()),
    }
}

pub async fn dial_press(
    kind: ActionKind,
    client: &Client,
    params: &ActionParams,
) -> ObsResult<Option<String>> {
    match kind {
        ActionKind::Volume => {
            toggle_mute(client, params).await?;
            Ok(Some(volume_title(client, params).await?))
        }
        ActionKind::Tbar | ActionKind::TransitionDuration => {
            ensure_transition(client, params).await?;
            client
                .transitions()
                .trigger_studio_mode_transition()
                .await
                .map_err(text)?;
            Ok(None)
        }
        ActionKind::MediaJog => {
            media(client, params).await?;
            Ok(Some(media_title(client, params).await?))
        }
        ActionKind::Balance => {
            client
                .inputs()
                .set_input_audio_balance(
                    &SetInputAudioBalance::new(0.5).input_name(&params.input_name),
                )
                .await
                .map_err(text)?;
            Ok(Some(format_balance(0.5)))
        }
        ActionKind::SyncOffset => {
            client
                .inputs()
                .set_input_audio_sync_offset(
                    &SetInputAudioSyncOffset::new(0).input_name(&params.input_name),
                )
                .await
                .map_err(text)?;
            Ok(Some(format_sync_offset(0)))
        }
        _ => Ok(None),
    }
}

pub async fn toggle_mute(client: &Client, params: &ActionParams) -> ObsResult<bool> {
    Ok(client
        .inputs()
        .toggle_input_mute(&ToggleInputMute::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_muted)
}

async fn stream(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client.stream().stop_stream().await.map_err(text)?;
        return Ok(SegmentState::Inactive);
    }
    let active = client.stream().toggle_stream().await.map_err(text)?;
    Ok(flag(active.output_active))
}

async fn record(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client.record().stop_record().await.map_err(text)?;
        return Ok(SegmentState::Inactive);
    }
    let active = client.record().toggle_record().await.map_err(text)?;
    Ok(flag(active.output_active))
}

async fn record_pause(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client.record().resume_record().await.map_err(text)?;
        return Ok(SegmentState::Intermediate);
    }
    client.record().toggle_record_pause().await.map_err(text)?;
    let status = client.record().get_record_status().await.map_err(text)?;
    Ok(if status.output_paused {
        SegmentState::Active
    } else {
        SegmentState::Intermediate
    })
}

async fn replay(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client.outputs().stop_replay_buffer().await.map_err(text)?;
        return Ok(SegmentState::Inactive);
    }
    let active = client
        .outputs()
        .toggle_replay_buffer()
        .await
        .map_err(text)?;
    Ok(flag(active.output_active))
}

async fn virtual_cam(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client.outputs().stop_virtual_cam().await.map_err(text)?;
        return Ok(SegmentState::Inactive);
    }
    let active = client.outputs().toggle_virtual_cam().await.map_err(text)?;
    Ok(flag(active.output_active))
}

async fn studio(client: &Client, press: PressKind) -> ObsResult<SegmentState> {
    let enabled = client
        .ui()
        .get_studio_mode_enabled()
        .await
        .map_err(text)?
        .studio_mode_enabled;
    let next = press != PressKind::Long && !enabled;
    client
        .ui()
        .set_studio_mode_enabled(&SetStudioModeEnabled::new(next))
        .await
        .map_err(text)?;
    Ok(flag(next))
}

async fn studio_transition(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    apply_transition(client, params).await?;
    client
        .transitions()
        .trigger_studio_mode_transition()
        .await
        .map_err(text)?;
    Ok(SegmentState::Neutral)
}

/// Select the transition (and optionally override its duration/settings)
/// before a studio-mode transition request.
async fn apply_transition(client: &Client, params: &ActionParams) -> ObsResult<()> {
    if let Some(name) = blank(&params.transition_name) {
        client
            .transitions()
            .set_current_scene_transition(&SetCurrentSceneTransition::new(name))
            .await
            .map_err(text)?;
    }
    if params.transition_duration_ms > 0 {
        client
            .transitions()
            .set_current_scene_transition_duration(&SetCurrentSceneTransitionDuration::new(
                i64::from(params.transition_duration_ms),
            ))
            .await
            .map_err(text)?;
    }
    if let Some(settings) = transition_settings_value(params)? {
        client
            .transitions()
            .set_current_scene_transition_settings(
                &SetCurrentSceneTransitionSettings::new(settings).overlay(params.overlay),
            )
            .await
            .map_err(text)?;
    }
    Ok(())
}

/// Make the transition selected on the key the current one.
///
/// OBS only exposes T-Bar and duration requests for the current transition,
/// so a configured target has to be selected before those requests run.
async fn ensure_transition(client: &Client, params: &ActionParams) -> ObsResult<()> {
    let Some(name) = blank(&params.transition_name) else {
        return Ok(());
    };
    let current = client
        .transitions()
        .get_current_scene_transition()
        .await
        .map_err(text)?;
    if current.transition_name != name {
        client
            .transitions()
            .set_current_scene_transition(&SetCurrentSceneTransition::new(name))
            .await
            .map_err(text)?;
    }
    Ok(())
}

/// Read the settings of the current transition.
///
/// OBS only exposes settings for the current transition, so a named transition
/// that is not current is reported without changing OBS state.
pub async fn transition_settings(
    client: &Client,
    requested: &str,
) -> ObsResult<TransitionSettingsResult> {
    let current = client
        .transitions()
        .get_current_scene_transition()
        .await
        .map_err(text)?;
    let requested = requested.trim();
    if requested.is_empty() || requested == current.transition_name {
        return Ok(TransitionSettingsResult::Current(current.into()));
    }
    Ok(TransitionSettingsResult::NotCurrent {
        transition: requested.to_string(),
        current: current.transition_name,
    })
}

impl From<GetCurrentSceneTransitionResponse> for TransitionDetails {
    fn from(value: GetCurrentSceneTransitionResponse) -> Self {
        Self {
            transition_name: value.transition_name,
            transition_kind: value.transition_kind,
            transition_fixed: value.transition_fixed,
            transition_configurable: value.transition_configurable,
            transition_settings: value.transition_settings,
        }
    }
}

async fn scene(
    client: &Client,
    params: &ActionParams,
    output: SceneOutput,
    press: PressKind,
) -> ObsResult<SegmentState> {
    if params.scene_name.is_empty() {
        return Ok(SegmentState::Inactive);
    }
    if sends_preview(output, press) {
        return match client
            .scenes()
            .set_current_preview_scene(
                &SetCurrentPreviewScene::new().scene_name(&params.scene_name),
            )
            .await
        {
            Ok(()) => Ok(if output == SceneOutput::Preview {
                SegmentState::Active
            } else {
                SegmentState::Intermediate
            }),
            Err(_) => Ok(SegmentState::Inactive),
        };
    }
    client
        .scenes()
        .set_current_program_scene(&SetCurrentProgramScene::new().scene_name(&params.scene_name))
        .await
        .map_err(text)?;
    Ok(SegmentState::Active)
}

fn sends_preview(output: SceneOutput, press: PressKind) -> bool {
    match (output, press) {
        (SceneOutput::Preview, PressKind::Single) => true,
        (SceneOutput::Program | SceneOutput::Both, PressKind::Long) => true,
        (SceneOutput::Preview, PressKind::Long)
        | (SceneOutput::Program | SceneOutput::Both, PressKind::Single) => false,
    }
}

async fn scene_state(
    client: &Client,
    params: &ActionParams,
    output: SceneOutput,
) -> ObsResult<SegmentState> {
    if params.scene_name.is_empty() {
        return Ok(SegmentState::Inactive);
    }
    let program_match = if output == SceneOutput::Preview {
        false
    } else {
        let current = client
            .scenes()
            .get_current_program_scene()
            .await
            .map_err(text)?;
        current.scene_name == params.scene_name
    };
    if program_match {
        return Ok(SegmentState::Active);
    }
    if !follows_preview(output) {
        return Ok(SegmentState::Inactive);
    }
    Ok(if preview_matches(client, params).await {
        if output == SceneOutput::Preview {
            SegmentState::Active
        } else {
            SegmentState::Intermediate
        }
    } else {
        SegmentState::Inactive
    })
}

async fn preview_matches(client: &Client, params: &ActionParams) -> bool {
    match client.scenes().get_current_preview_scene().await {
        Ok(scene) => scene.scene_name == params.scene_name,
        Err(_) => false,
    }
}

async fn source(
    client: &Client,
    params: &ActionParams,
    press: PressKind,
) -> ObsResult<SegmentState> {
    let Some(item_id) = find_item(client, &params.scene_name, &params.source_name).await? else {
        return Err(format!(
            "scene item `{}` was not found in `{}`",
            params.source_name, params.scene_name
        ));
    };
    let enabled = if press == PressKind::Long {
        false
    } else {
        !client
            .scene_items()
            .get_scene_item_enabled(
                &GetSceneItemEnabled::new(item_id).scene_name(&params.scene_name),
            )
            .await
            .map_err(text)?
            .scene_item_enabled
    };
    client
        .scene_items()
        .set_scene_item_enabled(
            &SetSceneItemEnabled::new(item_id, enabled).scene_name(&params.scene_name),
        )
        .await
        .map_err(text)?;
    Ok(flag(enabled))
}

async fn mute(client: &Client, params: &ActionParams, press: PressKind) -> ObsResult<SegmentState> {
    if press == PressKind::Long {
        client
            .inputs()
            .set_input_mute(&SetInputMute::new(true).input_name(&params.input_name))
            .await
            .map_err(text)?;
        return Ok(SegmentState::Active);
    }
    let muted = client
        .inputs()
        .toggle_input_mute(&ToggleInputMute::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_muted;
    Ok(flag(muted))
}

async fn filter(
    client: &Client,
    params: &ActionParams,
    press: PressKind,
) -> ObsResult<SegmentState> {
    let current = client
        .filters()
        .get_source_filter(
            &GetSourceFilter::new(&params.filter_name).source_name(&params.source_name),
        )
        .await
        .map_err(text)?;
    let enabled = press != PressKind::Long && !current.filter_enabled;
    client
        .filters()
        .set_source_filter_enabled(
            &SetSourceFilterEnabled::new(&params.filter_name, enabled)
                .source_name(&params.source_name),
        )
        .await
        .map_err(text)?;
    Ok(flag(enabled))
}

async fn collection(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    client
        .config()
        .set_current_scene_collection(&SetCurrentSceneCollection::new(&params.collection_name))
        .await
        .map_err(text)?;
    Ok(SegmentState::Active)
}

async fn profile(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    client
        .config()
        .set_current_profile(&SetCurrentProfile::new(&params.profile_name))
        .await
        .map_err(text)?;
    Ok(SegmentState::Active)
}

async fn screenshot(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    if params.file_path.trim().is_empty() {
        return Err("screenshot file path is empty".into());
    }
    let mut request = SaveSourceScreenshot::new(&params.format, &params.file_path)
        .source_name(&params.source_name);
    if params.image_width > 0 {
        request = request.image_width(i64::from(params.image_width));
    }
    if params.image_height > 0 {
        request = request.image_height(i64::from(params.image_height));
    }
    if params.image_compression_quality >= 0 {
        request = request.image_compression_quality(i64::from(params.image_compression_quality));
    }
    client
        .sources()
        .save_source_screenshot(&request)
        .await
        .map_err(text)?;
    Ok(SegmentState::Neutral)
}

async fn hotkey(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    if !params.hotkey_name.trim().is_empty() {
        let mut request = TriggerHotkeyByName::new(&params.hotkey_name);
        if let Some(context) = blank(&params.hotkey_context) {
            request = request.context_name(context);
        }
        client
            .general()
            .trigger_hotkey_by_name(&request)
            .await
            .map_err(text)?;
    } else if !params.key_id.trim().is_empty() {
        client
            .general()
            .trigger_hotkey_by_key_sequence(
                &TriggerHotkeyByKeySequence::new(
                    KeyModifiers::new()
                        .shift(params.shift)
                        .control(params.control)
                        .alt(params.alt)
                        .command(params.command),
                )
                .key_id(&params.key_id),
            )
            .await
            .map_err(text)?;
    } else {
        return Err("hotkey name is empty".into());
    }
    Ok(SegmentState::Neutral)
}

async fn media(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    let action = match params.media_action.as_str() {
        "play" => ObsMediaInputAction::MediaInputActionPlay,
        "pause" => ObsMediaInputAction::MediaInputActionPause,
        "stop" => ObsMediaInputAction::MediaInputActionStop,
        "restart" => ObsMediaInputAction::MediaInputActionRestart,
        "next" => ObsMediaInputAction::MediaInputActionNext,
        "previous" => ObsMediaInputAction::MediaInputActionPrevious,
        _ => {
            let status = client
                .media_inputs()
                .get_media_input_status(&GetMediaInputStatus::new().input_name(&params.input_name))
                .await
                .map_err(text)?;
            if status.media_state == MEDIA_PLAYING {
                ObsMediaInputAction::MediaInputActionPause
            } else {
                ObsMediaInputAction::MediaInputActionPlay
            }
        }
    };
    client
        .media_inputs()
        .trigger_media_input_action(
            &TriggerMediaInputAction::new(action.as_str()).input_name(&params.input_name),
        )
        .await
        .map_err(text)?;
    fetch_state(ActionKind::Media, client, params, SceneOutput::Program).await
}

async fn raw_request(
    pool: &obs_pool::ObsPool,
    instance_id: &str,
    params: &ActionParams,
) -> ObsResult<SegmentState> {
    if params.request_type.trim().is_empty() {
        return Err("request type is empty".into());
    }
    let data = parse_json_object(&params.request_data)?;
    pool.raw_request(instance_id, &params.request_type, data)
        .await
        .map_err(|error| raw_text(&params.request_type, error))?;
    Ok(SegmentState::Neutral)
}

async fn raw_batch(
    pool: &obs_pool::ObsPool,
    instance_id: &str,
    params: &ActionParams,
) -> ObsResult<SegmentState> {
    let value = parse_json(&params.batch_requests)?;
    let calls = value
        .as_array()
        .ok_or_else(|| "batch requests must be a JSON array".to_string())?
        .iter()
        .map(|entry| {
            RawCall::new(
                entry
                    .get("requestType")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                entry
                    .get("requestData")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
        })
        .filter(|call| !call.request_type.is_empty())
        .collect::<Vec<_>>();
    pool.raw_batch(instance_id, &calls, params.halt_on_failure)
        .await
        .map_err(|error| raw_text("batch", error))?;
    Ok(SegmentState::Neutral)
}

async fn press_button(client: &Client, input: &str, property: &str) -> ObsResult<()> {
    client
        .inputs()
        .press_input_properties_button(&PressInputPropertiesButton::new(property).input_name(input))
        .await
        .map_err(text)
}

/// Looks a scene item up by source name.
///
/// Sent as an untyped request on purpose: OBS 30 answers `GetSceneItemList` with
/// `sceneItemBlendMode` as a string (`"OBS_BLEND_NORMAL"`), while the generated
/// response type decodes it as an integer, so the typed call fails with
/// `invalid type: string, expected i64` and every action that needs an item id
/// dies before it reaches OBS. Only the two fields used here are read, which
/// keeps the lookup working across that schema change.
async fn find_item(client: &Client, scene: &str, source: &str) -> ObsResult<Option<i64>> {
    let mut request = serde_json::Map::new();
    if !scene.trim().is_empty() {
        request.insert("sceneName".to_string(), json!(scene));
    }
    let response = client
        .raw_request("GetSceneItemList", Value::Object(request))
        .await
        .map_err(text)?;
    let items = response
        .get("sceneItems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(items.iter().find_map(|item| {
        let name = item.get("sourceName")?.as_str()?;
        if name != source {
            return None;
        }
        item.get("sceneItemId")?.as_i64()
    }))
}

pub async fn catalog(
    client: &Client,
    resource: &str,
    params: &ActionParams,
) -> ObsResult<Vec<String>> {
    let names = match resource {
        "scenes" => client
            .scenes()
            .get_scene_list(&GetSceneList::new())
            .await
            .map_err(text)?
            .scenes
            .into_iter()
            .map(|scene| scene.scene_name)
            .collect(),
        "sources" => {
            let mut names: Vec<String> = client
                .scenes()
                .get_scene_list(&GetSceneList::new())
                .await
                .map_err(text)?
                .scenes
                .into_iter()
                .map(|scene| scene.scene_name)
                .collect();
            names.extend(
                client
                    .inputs()
                    .get_input_list(&GetInputList::new())
                    .await
                    .map_err(text)?
                    .inputs
                    .into_iter()
                    .map(|input| input.input_name),
            );
            names.sort();
            names.dedup();
            names
        }
        "sceneItems" => client
            .scene_items()
            .get_scene_item_list(&GetSceneItemList::new().scene_name(&params.scene_name))
            .await
            .map_err(text)?
            .scene_items
            .into_iter()
            .map(|item| item.source_name)
            .collect(),
        "inputs" => client
            .inputs()
            .get_input_list(&GetInputList::new())
            .await
            .map_err(text)?
            .inputs
            .into_iter()
            .map(|input| input.input_name)
            .collect(),
        "collections" => {
            client
                .config()
                .get_scene_collection_list()
                .await
                .map_err(text)?
                .scene_collections
        }
        "profiles" => {
            client
                .config()
                .get_profile_list()
                .await
                .map_err(text)?
                .profiles
        }
        "hotkeys" => {
            client
                .general()
                .get_hotkey_list()
                .await
                .map_err(text)?
                .hotkeys
        }
        "filters" => client
            .filters()
            .get_source_filter_list(&GetSourceFilterList::new().source_name(&params.source_name))
            .await
            .map_err(text)?
            .filters
            .into_iter()
            .map(|filter| filter.filter_name)
            .collect(),
        "transitions" => client
            .transitions()
            .get_scene_transition_list()
            .await
            .map_err(text)?
            .transitions
            .into_iter()
            .map(|transition| transition.transition_name)
            .collect(),
        "outputs" => client
            .outputs()
            .get_output_list()
            .await
            .map_err(text)?
            .outputs
            .into_iter()
            .map(|output| output.output_name)
            .collect(),
        _ => Vec::new(),
    };
    Ok(names)
}

async fn set_transition(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    if params.transition_name.trim().is_empty() {
        return Err("transition name is empty".into());
    }
    apply_transition(client, params).await?;
    Ok(SegmentState::Active)
}

async fn open_projector(client: &Client, params: &ActionParams) -> ObsResult<SegmentState> {
    if params.projector_type == "source" {
        if params.source_name.trim().is_empty() {
            return Err("projector source name is empty".into());
        }
        let mut request = OpenSourceProjector::new().source_name(&params.source_name);
        if params.monitor_index >= 0 {
            request = request.monitor_index(i64::from(params.monitor_index));
        }
        if let Some(geometry) = blank(&params.projector_geometry) {
            request = request.projector_geometry(geometry);
        }
        client
            .ui()
            .open_source_projector(&request)
            .await
            .map_err(text)?;
    } else {
        let mix = match params.projector_type.as_str() {
            "preview" => "OBS_WEBSOCKET_VIDEO_MIX_TYPE_PREVIEW",
            "multiview" => "OBS_WEBSOCKET_VIDEO_MIX_TYPE_MULTIVIEW",
            _ => "OBS_WEBSOCKET_VIDEO_MIX_TYPE_PROGRAM",
        };
        let mut request = OpenVideoMixProjector::new(mix);
        if params.monitor_index >= 0 {
            request = request.monitor_index(i64::from(params.monitor_index));
        }
        if let Some(geometry) = blank(&params.projector_geometry) {
            request = request.projector_geometry(geometry);
        }
        client
            .ui()
            .open_video_mix_projector(&request)
            .await
            .map_err(text)?;
    }
    Ok(SegmentState::Neutral)
}

async fn output(
    client: &Client,
    params: &ActionParams,
    press: PressKind,
) -> ObsResult<SegmentState> {
    if params.output_name.trim().is_empty() {
        return Err("output name is empty".into());
    }
    if press == PressKind::Long {
        client
            .outputs()
            .stop_output(&StopOutput::new(&params.output_name))
            .await
            .map_err(text)?;
        return Ok(SegmentState::Inactive);
    }
    let active = client
        .outputs()
        .toggle_output(&ToggleOutput::new(&params.output_name))
        .await
        .map_err(text)?;
    Ok(flag(active.output_active))
}

async fn monitor(
    client: &Client,
    params: &ActionParams,
    press: PressKind,
) -> ObsResult<SegmentState> {
    let selected = monitor_obs_type(params);
    let next = if press == PressKind::Long {
        MONITOR_NONE
    } else {
        let current = client
            .inputs()
            .get_input_audio_monitor_type(
                &GetInputAudioMonitorType::new().input_name(&params.input_name),
            )
            .await
            .map_err(text)?
            .monitor_type;
        if current == selected {
            MONITOR_NONE
        } else {
            selected
        }
    };
    client
        .inputs()
        .set_input_audio_monitor_type(
            &SetInputAudioMonitorType::new(next).input_name(&params.input_name),
        )
        .await
        .map_err(text)?;
    Ok(flag(next != MONITOR_NONE))
}

async fn rotate_tbar(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
    stored: Option<f64>,
) -> ObsResult<RotateOutcome> {
    let enabled = client
        .ui()
        .get_studio_mode_enabled()
        .await
        .map_err(text)?
        .studio_mode_enabled;
    if !enabled {
        return Err("studio mode is disabled".into());
    }
    ensure_transition(client, params).await?;
    let current = match stored {
        Some(position) => position,
        None => match client
            .transitions()
            .get_current_scene_transition_cursor()
            .await
        {
            Ok(cursor) if cursor.transition_cursor < 1.0 => cursor.transition_cursor,
            _ => 0.0,
        },
    };
    let step = f64::from(dial_step(params, 5.0)) / 100.0;
    let next = (current + f64::from(ticks) * step).clamp(0.0, 1.0);
    let release = next <= 0.0 || next >= 1.0;
    // Typed SetTBarPosition.position is i64; send a float via raw request.
    client
        .raw_request(
            "SetTBarPosition",
            json!({ "position": next, "release": release }),
        )
        .await
        .map_err(text)?;
    let stored = if release { 0.0 } else { next };
    Ok(RotateOutcome {
        title: tbar_title(stored),
        indicator: tbar_indicator(stored),
        tbar_position: Some(stored),
    })
}

async fn rotate_duration(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
) -> ObsResult<RotateOutcome> {
    ensure_transition(client, params).await?;
    let current = client
        .transitions()
        .get_current_scene_transition()
        .await
        .map_err(text)?;
    let current_ms = current.transition_duration.unwrap_or(300);
    let step = i64::from(dial_step(params, 50.0).round() as i32);
    let next = (current_ms + i64::from(ticks) * step).clamp(50, 20_000);
    client
        .transitions()
        .set_current_scene_transition_duration(&SetCurrentSceneTransitionDuration::new(next))
        .await
        .map_err(text)?;
    Ok(RotateOutcome {
        title: format!("{next} ms"),
        indicator: duration_indicator(next),
        tbar_position: None,
    })
}

async fn rotate_media(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
) -> ObsResult<RotateOutcome> {
    let step_ms = i64::from((dial_step(params, 5.0) * 1000.0).round() as i32) * i64::from(ticks);
    client
        .media_inputs()
        .offset_media_input_cursor(
            &OffsetMediaInputCursor::new(step_ms).input_name(&params.input_name),
        )
        .await
        .map_err(text)?;
    let label = media_label(client, params).await?;
    Ok(RotateOutcome {
        title: label.text,
        indicator: label.indicator.unwrap_or(0),
        tbar_position: None,
    })
}

async fn rotate_balance(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
) -> ObsResult<RotateOutcome> {
    let current = client
        .inputs()
        .get_input_audio_balance(&GetInputAudioBalance::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_audio_balance;
    let step = f64::from(dial_step(params, 5.0)) / 100.0;
    let next = (current + f64::from(ticks) * step).clamp(0.0, 1.0);
    client
        .inputs()
        .set_input_audio_balance(&SetInputAudioBalance::new(next).input_name(&params.input_name))
        .await
        .map_err(text)?;
    Ok(RotateOutcome {
        title: format_balance(next),
        indicator: balance_indicator(next),
        tbar_position: None,
    })
}

async fn rotate_sync_offset(
    client: &Client,
    params: &ActionParams,
    ticks: i32,
) -> ObsResult<RotateOutcome> {
    let current = client
        .inputs()
        .get_input_audio_sync_offset(&GetInputAudioSyncOffset::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_audio_sync_offset;
    let step = i64::from(dial_step(params, 10.0).round() as i32);
    let next = (current + i64::from(ticks) * step).clamp(-950, 20_000);
    client
        .inputs()
        .set_input_audio_sync_offset(
            &SetInputAudioSyncOffset::new(next).input_name(&params.input_name),
        )
        .await
        .map_err(text)?;
    Ok(RotateOutcome {
        title: format_sync_offset(next),
        indicator: sync_indicator(next),
        tbar_position: None,
    })
}

async fn current_transition_ms(client: &Client) -> ObsResult<i64> {
    Ok(client
        .transitions()
        .get_current_scene_transition()
        .await
        .map_err(text)?
        .transition_duration
        .unwrap_or(300))
}

async fn media_label(client: &Client, params: &ActionParams) -> ObsResult<LiveLabel> {
    let status = client
        .media_inputs()
        .get_media_input_status(&GetMediaInputStatus::new().input_name(&params.input_name))
        .await
        .map_err(text)?;
    let cursor = status.media_cursor.unwrap_or(0);
    let duration = status.media_duration.unwrap_or(0);
    Ok(LiveLabel {
        text: format!(
            "{} / {}",
            format_timecode(cursor),
            format_timecode(duration)
        ),
        indicator: Some(media_indicator(cursor, duration)),
    })
}

async fn media_title(client: &Client, params: &ActionParams) -> ObsResult<String> {
    Ok(media_label(client, params).await?.text)
}

async fn current_balance(client: &Client, params: &ActionParams) -> ObsResult<f64> {
    Ok(client
        .inputs()
        .get_input_audio_balance(&GetInputAudioBalance::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_audio_balance)
}

async fn current_sync_offset(client: &Client, params: &ActionParams) -> ObsResult<i64> {
    Ok(client
        .inputs()
        .get_input_audio_sync_offset(&GetInputAudioSyncOffset::new().input_name(&params.input_name))
        .await
        .map_err(text)?
        .input_audio_sync_offset)
}

fn tbar_title(position: f64) -> String {
    format!("{:.0}%", position * 100.0)
}

fn volume_indicator(db: f64) -> u8 {
    scale_indicator(db, -96.0, 26.0)
}

fn tbar_indicator(position: f64) -> u8 {
    scale_indicator(position * 100.0, 0.0, 100.0)
}

fn duration_indicator(ms: i64) -> u8 {
    scale_indicator(ms as f64, 50.0, 20_000.0)
}

fn media_indicator(cursor: i64, duration: i64) -> u8 {
    if duration <= 0 {
        0
    } else {
        scale_indicator(cursor as f64, 0.0, duration as f64)
    }
}

fn balance_indicator(value: f64) -> u8 {
    scale_indicator(value * 100.0, 0.0, 100.0)
}

fn sync_indicator(ms: i64) -> u8 {
    scale_indicator(ms as f64, -950.0, 20_000.0)
}

pub fn scale_indicator(value: f64, min: f64, max: f64) -> u8 {
    if max <= min {
        return 0;
    }
    (((value - min) / (max - min)) * 100.0)
        .clamp(0.0, 100.0)
        .round() as u8
}

fn format_balance(value: f64) -> String {
    let offset = ((value - 0.5) * 200.0).round() as i32;
    if offset.abs() < 1 {
        "C".into()
    } else if offset < 0 {
        format!("L {}", -offset)
    } else {
        format!("R {offset}")
    }
}

fn format_sync_offset(ms: i64) -> String {
    if ms >= 0 {
        format!("+{ms} ms")
    } else {
        format!("{ms} ms")
    }
}

fn format_timecode(ms: i64) -> String {
    let total = ms.max(0) / 1000;
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn monitor_obs_type(params: &ActionParams) -> &'static str {
    match params.monitor_type.as_str() {
        "monitorOnly" => MONITOR_ONLY,
        _ => MONITOR_BOTH,
    }
}

fn dial_step(params: &ActionParams, default: f32) -> f32 {
    if params.dial_step == 0.0 {
        default
    } else {
        params.dial_step
    }
}

fn output_flag(active: bool, paused: bool) -> SegmentState {
    if paused {
        SegmentState::Intermediate
    } else {
        flag(active)
    }
}

fn flag(active: bool) -> SegmentState {
    if active {
        SegmentState::Active
    } else {
        SegmentState::Inactive
    }
}

fn blank(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn parse_json_object(text: &str) -> ObsResult<Value> {
    let value = parse_json(text)?;
    if value.is_object() || value.is_null() {
        Ok(if value.is_null() { json!({}) } else { value })
    } else {
        Err("request data must be a JSON object".into())
    }
}

fn transition_settings_value(params: &ActionParams) -> ObsResult<Option<Value>> {
    let trimmed = params.transition_settings.trim();
    if trimmed.is_empty() || trimmed == "{}" {
        return Ok(None);
    }
    let value = parse_json_object(trimmed)?;
    if value
        .as_object()
        .is_some_and(|settings| settings.is_empty())
    {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

fn parse_json(text: &str) -> ObsResult<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(trimmed).map_err(|error| format!("invalid JSON: {error}"))
}

fn text(error: obs_websocket::Error) -> String {
    error.to_string()
}

fn raw_text(request_type: &str, error: obs_pool::CallError) -> String {
    match error {
        obs_pool::CallError::Obs(obs_websocket::Error::Request { code, comment }) => {
            let comment = comment.unwrap_or_else(|| "request failed".into());
            format!("{request_type} failed ({code}): {comment}")
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::{ActionKind, PressKind};
    use obs_pool::{mock::MockObs, ObsInstanceConfig, ObsPool, PoolOptions};

    fn instance(id: &str, port: u16) -> ObsInstanceConfig {
        ObsInstanceConfig {
            id: id.into(),
            name: id.into(),
            host: "127.0.0.1".into(),
            port,
            password: String::new(),
            color: "#4c8dff".into(),
            enabled: true,
        }
    }

    #[tokio::test]
    async fn fans_a_toggle_out_to_every_target() {
        let first = MockObs::spawn(None).await;
        let second = MockObs::spawn(None).await;
        let pool = ObsPool::new(PoolOptions::for_tests());
        pool.reconcile(
            vec![instance("a", first.port), instance("b", second.port)],
            vec![],
        )
        .await;
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                let ready = pool.client("a").await.is_ok() && pool.client("b").await.is_ok();
                if ready {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("both instances connected");

        for id in ["a", "b"] {
            let client = pool.client(id).await.unwrap();
            let state = execute(
                &pool,
                id,
                ActionKind::Stream,
                &client,
                &ActionParams::default(),
                SceneOutput::Program,
                PressKind::Single,
            )
            .await
            .unwrap();
            assert_eq!(state, SegmentState::Active);
        }

        for server in [&first, &second] {
            let requests = server.requests().await;
            assert!(
                sent(&requests, "ToggleStream"),
                "ToggleStream was not sent: {requests:?}"
            );
        }
    }

    fn sent(requests: &[serde_json::Value], request_type: &str) -> bool {
        requests.iter().any(|request| {
            request
                .pointer("/d/requestType")
                .and_then(|value| value.as_str())
                == Some(request_type)
        })
    }

    fn request_data<'a>(
        requests: &'a [serde_json::Value],
        request_type: &str,
    ) -> Option<&'a serde_json::Value> {
        requests.iter().rev().find_map(|request| {
            (request
                .pointer("/d/requestType")
                .and_then(|value| value.as_str())
                == Some(request_type))
            .then(|| request.pointer("/d/requestData"))
            .flatten()
        })
    }

    fn request_data_all<'a>(
        requests: &'a [serde_json::Value],
        request_type: &str,
    ) -> Vec<&'a serde_json::Value> {
        requests
            .iter()
            .filter_map(|request| {
                (request
                    .pointer("/d/requestType")
                    .and_then(|value| value.as_str())
                    == Some(request_type))
                .then(|| request.pointer("/d/requestData"))
                .flatten()
            })
            .collect()
    }

    async fn connect_one() -> (MockObs, ObsPool, String) {
        let server = MockObs::spawn(None).await;
        let pool = ObsPool::new(PoolOptions::for_tests());
        pool.reconcile(vec![instance("a", server.port)], vec![])
            .await;
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                if pool.client("a").await.is_ok() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("instance connected");
        (server, pool, "a".into())
    }

    #[tokio::test]
    async fn split_record_sends_split_record_file() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        execute(
            &pool,
            &id,
            ActionKind::SplitRecord,
            &client,
            &ActionParams::default(),
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        assert!(sent(&server.requests().await, "SplitRecordFile"));
    }

    #[tokio::test]
    async fn output_toggle_sends_toggle_output() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            output_name: "vertical".into(),
            ..ActionParams::default()
        };
        execute(
            &pool,
            &id,
            ActionKind::Output,
            &client,
            &params,
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        assert!(sent(&server.requests().await, "ToggleOutput"));
    }

    #[tokio::test]
    async fn tbar_holds_then_releases_at_full() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let first = rotate(
            ActionKind::Tbar,
            &client,
            &ActionParams::default(),
            1,
            Some(0.0),
        )
        .await
        .unwrap();
        assert_eq!(first.tbar_position, Some(0.05));
        assert_eq!(first.indicator, 5);
        let requests = server.requests().await;
        let data = request_data(&requests, "SetTBarPosition").unwrap();
        assert_eq!(data["release"], false);
        assert!((data["position"].as_f64().unwrap() - 0.05).abs() < 0.001);

        let last = rotate(
            ActionKind::Tbar,
            &client,
            &ActionParams::default(),
            1,
            Some(0.95),
        )
        .await
        .unwrap();
        assert_eq!(last.tbar_position, Some(0.0));
        let requests = server.requests().await;
        let data = request_data(&requests, "SetTBarPosition").unwrap();
        assert_eq!(data["release"], true);
        assert!((data["position"].as_f64().unwrap() - 1.0).abs() < 0.001);
    }

    #[tokio::test]
    async fn transition_duration_clamps_to_obs_range() {
        let (_server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let outcome = rotate(
            ActionKind::TransitionDuration,
            &client,
            &ActionParams::default(),
            -100,
            None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.title, "50 ms");
        assert_eq!(outcome.indicator, 0);
    }

    #[tokio::test]
    async fn studio_transition_applies_the_selected_transition() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            transition_name: "Wipe".into(),
            transition_duration_ms: 500,
            transition_settings: r#"{"path":"stinger.webm"}"#.into(),
            overlay: true,
            ..ActionParams::default()
        };
        execute(
            &pool,
            &id,
            ActionKind::StudioTransition,
            &client,
            &params,
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        let requests = server.requests().await;
        assert!(sent(&requests, "TriggerStudioModeTransition"));
        assert_eq!(
            request_data(&requests, "SetCurrentSceneTransition").unwrap()["transitionName"],
            "Wipe"
        );
        assert_eq!(
            request_data(&requests, "SetCurrentSceneTransitionDuration").unwrap()
                ["transitionDuration"],
            500
        );
        let settings = request_data(&requests, "SetCurrentSceneTransitionSettings").unwrap();
        assert_eq!(settings["transitionSettings"]["path"], "stinger.webm");
        assert_eq!(settings["overlay"], true);
    }

    #[tokio::test]
    async fn screenshot_forwards_size_and_quality() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            source_name: "Game".into(),
            file_path: "/tmp/frame.png".into(),
            image_width: 640,
            image_height: 360,
            image_compression_quality: 80,
            ..ActionParams::default()
        };
        execute(
            &pool,
            &id,
            ActionKind::Screenshot,
            &client,
            &params,
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        let requests = server.requests().await;
        let data = request_data(&requests, "SaveSourceScreenshot").unwrap();
        assert_eq!(data["imageWidth"], 640);
        assert_eq!(data["imageHeight"], 360);
        assert_eq!(data["imageCompressionQuality"], 80);
    }

    #[tokio::test]
    async fn hotkey_forwards_its_context_name() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            hotkey_name: "OBSBasic.StartStreaming".into(),
            hotkey_context: "Global".into(),
            ..ActionParams::default()
        };
        execute(
            &pool,
            &id,
            ActionKind::Hotkey,
            &client,
            &params,
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        let requests = server.requests().await;
        assert_eq!(
            request_data(&requests, "TriggerHotkeyByName").unwrap()["contextName"],
            "Global"
        );
    }

    #[tokio::test]
    async fn projector_forwards_geometry() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            projector_type: "program".into(),
            projector_geometry: "x=0,y=0,width=640,height=360".into(),
            ..ActionParams::default()
        };
        execute(
            &pool,
            &id,
            ActionKind::Projector,
            &client,
            &params,
            SceneOutput::Program,
            PressKind::Single,
        )
        .await
        .unwrap();
        let requests = server.requests().await;
        assert_eq!(
            request_data(&requests, "OpenVideoMixProjector").unwrap()["projectorGeometry"],
            "x=0,y=0,width=640,height=360"
        );
    }

    #[tokio::test]
    async fn transition_duration_dial_switches_to_its_target() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            transition_name: "Wipe".into(),
            ..ActionParams::default()
        };
        let outcome = rotate(ActionKind::TransitionDuration, &client, &params, 1, None)
            .await
            .unwrap();
        assert_eq!(outcome.title, "350 ms");
        let requests = server.requests().await;
        assert_eq!(
            request_data(&requests, "SetCurrentSceneTransition").unwrap()["transitionName"],
            "Wipe"
        );
        assert_eq!(
            request_data(&requests, "SetCurrentSceneTransitionDuration").unwrap()
                ["transitionDuration"],
            350
        );
    }

    #[tokio::test]
    async fn tbar_dial_switches_to_its_target() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        let params = ActionParams {
            transition_name: "Wipe".into(),
            ..ActionParams::default()
        };
        rotate(ActionKind::Tbar, &client, &params, 1, Some(0.0))
            .await
            .unwrap();
        let requests = server.requests().await;
        assert_eq!(
            request_data(&requests, "SetCurrentSceneTransition").unwrap()["transitionName"],
            "Wipe"
        );
    }

    #[tokio::test]
    async fn transition_settings_does_not_switch_the_current_transition() {
        let (server, pool, id) = connect_one().await;
        let client = pool.client(&id).await.unwrap();
        match transition_settings(&client, "Wipe").await.unwrap() {
            TransitionSettingsResult::NotCurrent {
                transition,
                current,
            } => {
                assert_eq!(transition, "Wipe");
                assert_eq!(current, "Fade");
            }
            _ => panic!("expected a non-current transition"),
        }
        let requests = server.requests().await;
        assert!(request_data_all(&requests, "SetCurrentSceneTransition").is_empty());

        match transition_settings(&client, "Fade").await.unwrap() {
            TransitionSettingsResult::Current(details) => {
                assert_eq!(details.transition_name, "Fade");
                assert_eq!(details.transition_kind, "fade_transition");
            }
            _ => panic!("expected the current transition"),
        }
    }

    #[test]
    fn maps_dial_values_onto_the_layout_bar() {
        assert_eq!(scale_indicator(-96.0, -96.0, 26.0), 0);
        assert_eq!(scale_indicator(26.0, -96.0, 26.0), 100);
        assert_eq!(scale_indicator(50.0, 0.0, 100.0), 50);
    }

    #[test]
    fn catalog_refresh_follows_obs_list_events() {
        let scene = Event::from_parts(
            "SceneCreated",
            json!({"sceneName": "Cam", "sceneUuid": "u", "isGroup": false}),
        )
        .unwrap();
        let input = Event::from_parts(
            "InputRemoved",
            json!({"inputName": "Mic", "inputUuid": "u"}),
        )
        .unwrap();
        let collection = Event::from_parts(
            "CurrentSceneCollectionChanged",
            json!({"sceneCollectionName": "Show"}),
        )
        .unwrap();
        let stream = Event::from_parts(
            "StreamStateChanged",
            json!({"outputActive": true, "outputState": "OBS_WEBSOCKET_OUTPUT_STARTED"}),
        )
        .unwrap();
        assert_eq!(
            catalog_refresh_for(&scene),
            CatalogRefresh::Resource("scenes")
        );
        assert_eq!(
            catalog_refresh_for(&input),
            CatalogRefresh::Resource("inputs")
        );
        assert_eq!(catalog_refresh_for(&collection), CatalogRefresh::All);
        assert_eq!(catalog_refresh_for(&stream), CatalogRefresh::None);
    }
}
