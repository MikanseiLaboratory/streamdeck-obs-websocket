import { useEffect, useId, useMemo, useRef, useState } from "react";
import {
  useGlobalSettings,
  usePluginMessage,
  useSendToPlugin,
  useSettings,
  useStreamDeck
} from "@mikanseilaboratory/streamdeck-pi-client";
import type { LiveInstance, ObsConfigBridge } from "./bridge";
import type {
  ActionParams,
  ActionSettings,
  GlobalSettings,
  InstanceConfig,
  SceneOutput,
  TargetGroup,
  TargetSelector
} from "./generated/contracts";

const emptyParams = (): ActionParams => ({
  sceneName: "",
  sourceName: "",
  inputName: "",
  filterName: "",
  collectionName: "",
  profileName: "",
  format: "png",
  filePath: "",
  imageWidth: 0,
  imageHeight: 0,
  imageCompressionQuality: -1,
  hotkeyName: "",
  hotkeyContext: "",
  keyId: "",
  shift: false,
  control: false,
  alt: false,
  command: false,
  chapterName: "",
  mediaAction: "toggle",
  stat: "fps",
  stepDb: 1,
  requestType: "",
  requestData: "{}",
  batchRequests: "[]",
  haltOnFailure: false,
  transitionName: "",
  transitionDurationMs: 0,
  transitionSettings: "{}",
  overlay: false,
  projectorType: "program",
  monitorIndex: -1,
  projectorGeometry: "",
  outputName: "",
  monitorType: "monitorAndOutput",
  dialStep: 0
});

const actionDefaults: ActionSettings = {
  common: { target: { kind: "all" }, sharedParams: true, sceneOutput: "program" },
  advanced: { longPress: false, longPressMs: 0 },
  shared: emptyParams(),
  params: {}
};

const defaultInstance = (): InstanceConfig => ({
  id: "localhost",
  name: "localhost",
  host: "127.0.0.1",
  port: 4455,
  password: "",
  color: "#4c8dff",
  enabled: true
});

const globalDefaults: GlobalSettings = {
  instances: [defaultInstance()],
  groups: [],
  longPressMs: 500,
  fgColor: "#f4f7fb"
};

type CatalogItem = { name: string; presentOn: string[]; missingOn: string[] };

type TransitionDetails = {
  type: "transitionSettings";
  transition: string;
  current: true;
  kind: string;
  fixed: boolean;
  configurable: boolean;
  settings: Record<string, unknown>;
};

type TransitionSettingsMessage =
  | TransitionDetails
  | { type: "transitionSettings"; transition?: string; currentTransition?: string; notCurrent: true }
  | { type: "transitionSettings"; transition?: string; error: string };

function sameJson(left: unknown, right: unknown) {
  return JSON.stringify(left) === JSON.stringify(right);
}

const KIND_FIELDS: Record<string, Array<keyof ActionParams>> = {
  scene: ["sceneName"],
  source: ["sceneName", "sourceName"],
  mute: ["inputName"],
  filter: ["sourceName", "filterName"],
  collection: ["collectionName"],
  profile: ["profileName"],
  screenshot: ["sourceName", "format", "filePath", "imageWidth", "imageHeight", "imageCompressionQuality"],
  hotkey: ["hotkeyName", "hotkeyContext", "keyId", "shift", "control", "alt", "command"],
  refreshbrowser: ["inputName"],
  refreshcapture: ["inputName"],
  chapter: ["chapterName"],
  media: ["inputName", "mediaAction"],
  stats: ["stat"],
  volume: ["inputName", "stepDb"],
  raw: ["requestType", "requestData"],
  rawbatch: ["batchRequests", "haltOnFailure"],
  transition: ["transitionName", "transitionDurationMs", "overlay"],
  studiotransition: ["transitionName", "transitionDurationMs", "overlay"],
  projector: ["projectorType", "sourceName", "monitorIndex", "projectorGeometry"],
  output: ["outputName"],
  monitor: ["inputName", "monitorType"],
  tbar: ["transitionName", "dialStep"],
  transitionduration: ["transitionName", "dialStep"],
  mediajog: ["inputName", "mediaAction", "dialStep"],
  balance: ["inputName", "dialStep"],
  syncoffset: ["inputName", "dialStep"]
};

const FIELD_CATALOG: Record<string, Partial<Record<keyof ActionParams, string>>> = {
  scene: { sceneName: "scenes" },
  source: { sceneName: "scenes", sourceName: "sceneItems" },
  mute: { inputName: "inputs" },
  filter: { sourceName: "sources", filterName: "filters" },
  collection: { collectionName: "collections" },
  profile: { profileName: "profiles" },
  screenshot: { sourceName: "sources" },
  hotkey: { hotkeyName: "hotkeys" },
  refreshbrowser: { inputName: "inputs" },
  refreshcapture: { inputName: "inputs" },
  media: { inputName: "inputs" },
  volume: { inputName: "inputs" },
  transition: { transitionName: "transitions" },
  studiotransition: { transitionName: "transitions" },
  projector: { sourceName: "sources" },
  output: { outputName: "outputs" },
  monitor: { inputName: "inputs" },
  tbar: { transitionName: "transitions" },
  transitionduration: { transitionName: "transitions" },
  mediajog: { inputName: "inputs" },
  balance: { inputName: "inputs" },
  syncoffset: { inputName: "inputs" }
};

const CONFIG_WINDOW = "obs-websocket-config";

export function App() {
  const deck = useStreamDeck();
  const kind = deck.actionInfo?.action.split(".").at(-1) ?? "stream";
  const global = useGlobalSettings<GlobalSettings>(globalDefaults);
  const action = useSettings<ActionSettings>(actionDefaults);
  const send = useSendToPlugin();
  const [statuses, setStatuses] = useState<LiveInstance[]>([]);
  const [catalogs, setCatalogs] = useState<Record<string, CatalogItem[]>>({});
  const settingsRef = useRef(global.settings);
  const statusRef = useRef(statuses);
  const listenersRef = useRef(new Set<(instances: LiveInstance[]) => void>());
  const configWindowRef = useRef<Window | null>(null);
  const sendRef = useRef(send);
  settingsRef.current = global.settings;
  statusRef.current = statuses;
  sendRef.current = send;

  usePluginMessage((payload: { type?: string; field?: string; instances?: LiveInstance[]; items?: CatalogItem[]; payload?: { type?: string; field?: string; instances?: LiveInstance[]; items?: CatalogItem[] } }) => {
    const body = payload.type ? payload : payload.payload;
    if (!body) return;
    const instances = body.instances;
    const items = body.items;
    const field = body.field;
    if (body.type === "status" && instances) {
      setStatuses((previous) => (sameJson(previous, instances) ? previous : instances));
    }
    if (body.type === "catalog" && field && items) {
      setCatalogs((previous) =>
        sameJson(previous[field], items) ? previous : { ...previous, [field]: items }
      );
    }
  });

  useEffect(() => {
    const bridge: ObsConfigBridge = {
      getSettings: () => settingsRef.current,
      setSettings: (next) => global.setSettings(next),
      reconnect: (id) => {
        const ids = id ? [id] : settingsRef.current.instances.map((instance) => instance.id);
        for (const item of ids) sendRef.current({ type: "reconnect", id: item });
      },
      subscribe: (listener) => {
        listenersRef.current.add(listener);
        listener(statusRef.current);
        return () => listenersRef.current.delete(listener);
      }
    };
    window.obsConfig = bridge;
    return () => {
      if (window.obsConfig === bridge) delete window.obsConfig;
    };
  }, [global.setSettings]);

  useEffect(() => {
    for (const listener of listenersRef.current) listener(statuses);
    const child = configWindowRef.current;
    if (child && !child.closed && child.opener === window) {
      child.refreshObsConfig?.(settingsRef.current, statuses);
    }
  }, [statuses, global.settings]);

  const target = action.settings.common?.target ?? { kind: "all" };
  const targetKey = JSON.stringify(target);
  const catalogFields = FIELD_CATALOG[kind] ?? {};
  const catalogKey = JSON.stringify({
    shared: {
      sceneName: action.settings.shared?.sceneName ?? "",
      sourceName: action.settings.shared?.sourceName ?? ""
    },
    perInstance:
      action.settings.common?.sharedParams === false
        ? Object.entries(action.settings.params ?? {}).map(([id, params]) => [
            id,
            params?.sceneName ?? "",
            params?.sourceName ?? ""
          ])
        : null
  });

  useEffect(() => {
    // The plugin pushes catalogs when OBS changes and when the inspector
    // appears. Re-querying on a timer replaced whole lists every 1.5 s and
    // made dropdowns impossible to use, so only ask on focus and when the
    // parameters that decide the list change.
    const fields = Object.entries(catalogFields);
    const refresh = () => {
      send({ type: "ready" });
      for (const [field, resource] of fields) send({ type: "query", resource, field });
    };
    refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [send, kind, targetKey, catalogKey]);

  const fields = KIND_FIELDS[kind] ?? [];
  const instances = global.settings.instances ?? [];
  const groups = global.settings.groups ?? [];

  const openConfig = () => {
    const features = "width=760,height=840";
    const existing = window.open("", CONFIG_WINDOW);
    if (!existing) return;
    let owned = false;
    try {
      owned = existing.opener === window;
    } catch {
      owned = false;
    }
    if (!owned) {
      existing.close();
      configWindowRef.current = window.open("./configuration.html", CONFIG_WINDOW, features);
      return;
    }
    const href = existing.location.href;
    if (href.includes("configuration.html")) {
      existing.focus();
      existing.refreshObsConfig?.(settingsRef.current, statusRef.current);
      configWindowRef.current = existing;
      return;
    }
    existing.location.href = new URL("./configuration.html", window.location.href).href;
    configWindowRef.current = existing;
  };

  return (
    <div className="sdpi-wrapper">
      <div className="sdpi-heading">Target</div>
      <TargetPicker
        instances={instances}
        groups={groups}
        statuses={statuses}
        value={target}
        onChange={(next) =>
          action.setSettings((previous) => ({
            ...previous,
            common: { ...previous.common, target: next }
          }))
        }
      />
      {fields.length > 0 && (
        <CheckRow
          label="Parameters"
          checked={action.settings.common?.sharedParams !== false}
          text="Same values for every target"
          onChange={(checked) =>
            action.setSettings((previous) => ({
              ...previous,
              common: { ...previous.common, sharedParams: checked }
            }))
          }
        />
      )}
      <CheckRow
        label="Long press"
        checked={!!action.settings.advanced?.longPress}
        text="Use the alternate action"
        onChange={(checked) =>
          action.setSettings((previous) => ({
            ...previous,
            advanced: { ...previous.advanced, longPress: checked }
          }))
        }
      />
      {fields.length > 0 && (
        <Params
          kind={kind}
          fields={fields}
          shared={action.settings.common?.sharedParams !== false}
          instances={instances}
          target={target}
          groups={groups}
          settings={action.settings}
          setSettings={action.setSettings}
          catalogs={catalogs}
        />
      )}
      <div className="sdpi-heading">Connections</div>
      <div className="sdpi-item">
        <div className="sdpi-item-label">OBS</div>
        <button className="sdpi-item-value" type="button" onClick={openConfig}>
          Manage instances
        </button>
      </div>
    </div>
  );
}

function TargetPicker({
  instances,
  groups,
  statuses,
  value,
  onChange
}: {
  instances: InstanceConfig[];
  groups: TargetGroup[];
  statuses: LiveInstance[];
  value: TargetSelector;
  onChange: (value: TargetSelector) => void;
}) {
  const [preferMultiple, setPreferMultiple] = useState(value.kind === "instances" && value.ids.length !== 1);
  useEffect(() => {
    if (value.kind !== "instances") setPreferMultiple(false);
  }, [value]);
  const mode = preferMultiple ? "multiple" : targetMode(value);
  const selected = value.kind === "instances" ? value.ids : [];
  return (
    <>
      <div type="select" className="sdpi-item">
        <div className="sdpi-item-label">Send to</div>
        <select
          className="sdpi-item-value select"
          value={mode}
          onChange={(event) => {
            const next = event.target.value;
            setPreferMultiple(next === "multiple");
            onChange(selectorFromMode(next, selected));
          }}
        >
          <option value="all">All enabled</option>
          {groups.map((group) => (
            <option key={group.id} value={`group:${group.id}`}>
              Group: {group.name || "Untitled"}
            </option>
          ))}
          {instances.map((instance) => (
            <option key={instance.id} value={`instance:${instance.id}`}>
              {instance.name || "OBS"}
              {instance.enabled ? "" : " (disabled)"}
            </option>
          ))}
          <option value="multiple">Multiple instances</option>
        </select>
      </div>
      {mode === "multiple" && (
        <div type="checkbox" className="sdpi-item targets">
          <div className="sdpi-item-label">Instances</div>
          <div className="sdpi-item-value">
            {instances.length === 0 && <span>No instances yet</span>}
            {instances.map((instance) => {
              const id = `target-${instance.id}`;
              const on = selected.includes(instance.id);
              const status = statuses.find((item) => item.id === instance.id)?.status?.kind;
              return (
                <div className="sdpi-item-child" key={instance.id}>
                  <input
                    id={id}
                    type="checkbox"
                    checked={on}
                    onChange={() => {
                      const ids = on ? selected.filter((item) => item !== instance.id) : [...selected, instance.id];
                      onChange({ kind: "instances", ids });
                    }}
                  />
                  <label htmlFor={id}>
                    <span></span>
                    <i className={`swatch status-dot ${status ?? ""}`} style={{ background: statusColor(status, instance.color) }} />
                    {instance.name || "OBS"}
                  </label>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </>
  );
}

function CheckRow({
  label,
  checked,
  text,
  onChange
}: {
  label: string;
  checked: boolean;
  text: string;
  onChange: (checked: boolean) => void;
}) {
  const id = `check-${label.replace(/\s+/g, "-").toLowerCase()}`;
  return (
    <div type="checkbox" className="sdpi-item">
      <div className="sdpi-item-label">{label}</div>
      <input id={id} className="sdpi-item-value" type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} />
      <label htmlFor={id}>
        <span></span>
        {text}
      </label>
    </div>
  );
}

function Params({
  kind,
  fields,
  shared,
  instances,
  target,
  groups,
  settings,
  setSettings,
  catalogs
}: {
  kind: string;
  fields: Array<keyof ActionParams>;
  shared: boolean;
  instances: InstanceConfig[];
  target: TargetSelector;
  groups: TargetGroup[];
  settings: ActionSettings;
  setSettings: (next: ActionSettings | ((previous: ActionSettings) => ActionSettings)) => void;
  catalogs: Record<string, CatalogItem[]>;
}) {
  const targeted = useMemo(() => instancesForTarget(instances, groups, target), [instances, groups, target]);
  const [selectedId, setSelectedId] = useState(targeted[0]?.id ?? "");
  const activeId = targeted.some((instance) => instance.id === selectedId) ? selectedId : targeted[0]?.id ?? "";
  const editors = shared
    ? [{ id: "shared", name: "Shared", params: settings.shared ?? emptyParams() }]
    : targeted
        .filter((instance) => instance.id === activeId)
        .map((instance) => ({
          id: instance.id,
          name: instance.name,
          params: settings.params?.[instance.id] ?? settings.shared ?? emptyParams()
        }));

  const write = (id: string, params: ActionParams) => {
    setSettings((previous) => {
      if (id === "shared") return { ...previous, shared: params };
      return { ...previous, params: { ...previous.params, [id]: params } };
    });
  };

  const writeTransitionSettings = (id: string, transitionSettings: string) => {
    setSettings((previous) => {
      const current = id === "shared"
        ? previous.shared ?? emptyParams()
        : previous.params?.[id] ?? previous.shared ?? emptyParams();
      const next = { ...current, transitionSettings };
      if (id === "shared") return { ...previous, shared: next };
      return { ...previous, params: { ...previous.params, [id]: next } };
    });
  };

  const partial = useMemo(() => {
    const unique = new Map<string, CatalogItem>();
    for (const items of Object.values(catalogs)) {
      for (const item of items) {
        if (item.missingOn.length > 0 && !unique.has(item.name)) unique.set(item.name, item);
      }
    }
    return [...unique.values()];
  }, [catalogs]);

  return (
    <>
      <div className="sdpi-heading">Action</div>
      {kind === "scene" && (
        <div type="select" className="sdpi-item">
          <div className="sdpi-item-label">Output</div>
          <select
            className="sdpi-item-value select"
            value={settings.common?.sceneOutput ?? "program"}
            onChange={(event) => {
              const sceneOutput = event.target.value as SceneOutput;
              setSettings((previous) => ({
                ...previous,
                common: { ...previous.common, sceneOutput }
              }));
            }}
          >
            <option value="program">Program</option>
            <option value="preview">Preview</option>
            <option value="both">Both</option>
          </select>
        </div>
      )}
      {!shared && (
        <div type="select" className="sdpi-item">
          <div className="sdpi-item-label">Instance</div>
          <select className="sdpi-item-value select" value={activeId} onChange={(event) => setSelectedId(event.target.value)}>
            {targeted.map((instance) => (
              <option key={instance.id} value={instance.id}>
                {instance.name || "OBS"}
              </option>
            ))}
          </select>
        </div>
      )}
      {editors.map((editor) => (
        <ParamFields
          key={editor.id}
          kind={kind}
          fields={fields}
          params={editor.params}
          catalogs={catalogs}
          onChange={(params) => write(editor.id, params)}
        />
      ))}
      {(kind === "transition" || kind === "studiotransition") &&
        editors.map((editor) => (
          <TransitionSettingsEditor
            key={`transition-settings-${editor.id}`}
            transitionName={editor.params.transitionName ?? ""}
            instanceId={editor.id}
            settings={editor.params.transitionSettings ?? "{}"}
            onChange={(transitionSettings) => writeTransitionSettings(editor.id, transitionSettings)}
          />
        ))}
      {partial.length > 0 && (
        <p className="caution">Some names exist on only part of the selection: {partial.map((item) => item.name).join(", ")}</p>
      )}
    </>
  );
}

function ParamFields({
  kind,
  fields,
  params,
  catalogs,
  onChange
}: {
  kind: string;
  fields: Array<keyof ActionParams>;
  params: ActionParams;
  catalogs: Record<string, CatalogItem[]>;
  onChange: (params: ActionParams) => void;
}) {
  return (
    <>
      {fields.map((field) => (
        <Field
          key={field}
          kind={kind}
          field={field}
          params={params}
          suggestions={(catalogs[field] ?? []).map((item) => item.name)}
          onChange={onChange}
        />
      ))}
    </>
  );
}

function Field({
  kind,
  field,
  params,
  suggestions,
  onChange
}: {
  kind: string;
  field: keyof ActionParams;
  params: ActionParams;
  suggestions: string[];
  onChange: (params: ActionParams) => void;
}) {
  const value = params[field];
  if (typeof value === "boolean") {
    const id = `field-${field}`;
    return (
      <div type="checkbox" className="sdpi-item">
        <div className="sdpi-item-label">{label(field, kind)}</div>
        <input
          id={id}
          className="sdpi-item-value"
          type="checkbox"
          checked={value}
          onChange={(event) => onChange({ ...params, [field]: event.target.checked })}
        />
        <label htmlFor={id}>
          <span></span>
          {label(field, kind)}
        </label>
      </div>
    );
  }
  if (field === "mediaAction" || field === "stat" || field === "format" || field === "projectorType" || field === "monitorType") {
    const options =
      field === "stat"
        ? ["fps", "cpu", "memory", "dropped"]
        : field === "format"
          ? ["png", "jpg", "webp"]
          : field === "projectorType"
            ? [
                { value: "program", label: "Program" },
                { value: "preview", label: "Preview" },
                { value: "multiview", label: "Multiview" },
                { value: "source", label: "Source" }
              ]
            : field === "monitorType"
              ? [
                  { value: "monitorAndOutput", label: "Monitor and output" },
                  { value: "monitorOnly", label: "Monitor only" }
                ]
              : ["toggle", "play", "pause", "stop", "restart", "next", "previous"].map((option) => ({
                  value: option,
                  label: option
                }));
    const choices = options.map((option) => (typeof option === "string" ? { value: option, label: option } : option));
    return (
      <div type="select" className="sdpi-item">
        <div className="sdpi-item-label">{label(field, kind)}</div>
        <select className="sdpi-item-value select" value={String(value)} onChange={(event) => onChange({ ...params, [field]: event.target.value })}>
          {choices.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </div>
    );
  }
  const integer =
    field === "monitorIndex" ||
    field === "transitionDurationMs" ||
    field === "imageWidth" ||
    field === "imageHeight" ||
    field === "imageCompressionQuality";
  const numeric = integer || field === "stepDb" || field === "dialStep";
  const wide = field === "requestData" || field === "batchRequests";
  const catalogField =
    field === "sceneName" ||
    field === "sourceName" ||
    field === "inputName" ||
    field === "filterName" ||
    field === "collectionName" ||
    field === "profileName" ||
    field === "hotkeyName" ||
    field === "transitionName" ||
    field === "outputName";
  if (catalogField && suggestions.length > 0) {
    const current = String(value);
    const options = suggestions.includes(current) || current === "" ? suggestions : [current, ...suggestions];
    return (
      <div type="select" className="sdpi-item">
        <div className="sdpi-item-label">{label(field, kind)}</div>
        <select
          className="sdpi-item-value select"
          value={current}
          onChange={(event) => onChange({ ...params, [field]: event.target.value })}
        >
          <option value="">{current ? "—" : "Select…"}</option>
          {options.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
        </select>
      </div>
    );
  }
  return (
    <div className="sdpi-item">
      <div className="sdpi-item-label">{label(field, kind)}</div>
      {wide ? (
        <textarea
          className="sdpi-item-value"
          rows={4}
          value={String(value)}
          onChange={(event) => onChange({ ...params, [field]: event.target.value })}
        />
      ) : (
        <input
          className="sdpi-item-value"
          type={numeric ? "number" : "text"}
          value={String(value)}
          step={numeric ? (integer ? "1" : "0.5") : undefined}
          onChange={(event) => onChange({ ...params, [field]: numeric ? Number(event.target.value) : event.target.value })}
        />
      )}
    </div>
  );
}

const TRANSITION_SETTING_LABELS: Record<string, string> = {
  path: "Stinger file",
  transition_point: "Transition point",
  tp_type: "Transition point type",
  audio_monitoring: "Audio monitoring",
  audio_fade_style: "Audio fade style",
  hw_decode: "Hardware decode",
  preload: "Preload video",
  track_matte_enabled: "Track matte",
  track_matte_layout: "Track matte layout",
  track_matte_path: "Track matte file",
  invert_matte: "Invert matte",
  enable_monitoring: "Monitor stinger audio",
  stingerPath: "Stinger file",
  stingerPointA: "Transition point A",
  stingerPointB: "Transition point B",
  stingerPointType: "Transition point type",
  stingerAudioTrack: "Audio track",
  stingerAudioMonitor: "Audio monitoring",
  stingerMuted: "Mute audio",
  stingerLoops: "Loop"
};

const TRANSITION_SETTING_CHOICES: Record<string, Array<{ value: number; label: string }>> = {
  tp_type: [
    { value: 0, label: "Time (ms)" },
    { value: 1, label: "Frames" }
  ],
  audio_monitoring: [
    { value: 0, label: "None" },
    { value: 1, label: "Monitor only" },
    { value: 2, label: "Monitor and output" }
  ],
  audio_fade_style: [
    { value: 0, label: "Fade out / fade in" },
    { value: 1, label: "Crossfade" }
  ],
  track_matte_layout: [
    { value: 0, label: "Horizontal" },
    { value: 1, label: "Vertical" },
    { value: 2, label: "Separate file" },
    { value: 3, label: "Mask" }
  ]
};

function humanizeTransitionSetting(key: string) {
  const known = TRANSITION_SETTING_LABELS[key];
  if (known) return known;
  return key
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .replace(/\b\w/g, (char) => char.toUpperCase());
}

function isSettingObject(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function parseTransitionSettings(text: string): Record<string, unknown> | null {
  if (!text.trim()) return {};
  try {
    const value: unknown = JSON.parse(text);
    return isSettingObject(value) ? value : null;
  } catch {
    return null;
  }
}

function isEmptyTransitionSettings(text: string) {
  const value = parseTransitionSettings(text);
  return value === null || Object.keys(value).length === 0;
}

function emptySetting(value: unknown): unknown {
  if (typeof value === "boolean") return false;
  if (typeof value === "number") return 0;
  if (Array.isArray(value)) return [];
  if (isSettingObject(value)) return {};
  return "";
}

function isSettingColor(value: string) {
  return /^#[0-9a-fA-F]{6}$/.test(value);
}

function TransitionSettingsEditor({
  transitionName,
  instanceId,
  settings,
  onChange
}: {
  transitionName: string;
  instanceId: string;
  settings: string;
  onChange: (settings: string) => void;
}) {
  const send = useSendToPlugin();
  const [details, setDetails] = useState<TransitionDetails | null>(null);
  const [notCurrent, setNotCurrent] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const requestedRef = useRef(transitionName);
  const initializedRef = useRef(false);
  const reloadPendingRef = useRef(false);
  const forceApplyRef = useRef(false);
  const previousTransitionRef = useRef(transitionName);

  useEffect(() => {
    const transitionChanged = previousTransitionRef.current !== transitionName;
    previousTransitionRef.current = transitionName;
    requestedRef.current = transitionName;
    initializedRef.current = false;
    reloadPendingRef.current = false;
    forceApplyRef.current = transitionChanged;
    setDetails(null);
    setNotCurrent(null);
    setError(null);
    setLoading(true);
    const timer = window.setTimeout(() => {
      send({ type: "transitionSettings", transition: transitionName, instance: instanceId });
    }, 200);
    return () => window.clearTimeout(timer);
  }, [send, transitionName, instanceId]);

  usePluginMessage((payload: TransitionSettingsMessage) => {
    if (payload.type !== "transitionSettings") return;
    const requested = requestedRef.current;
    if (payload.transition && requested && payload.transition !== requested) return;
    setLoading(false);
    if ("error" in payload) {
      reloadPendingRef.current = false;
      forceApplyRef.current = false;
      setDetails(null);
      setError(payload.error);
      return;
    }
    if ("notCurrent" in payload) {
      reloadPendingRef.current = false;
      setDetails(null);
      setNotCurrent(payload.currentTransition ?? "another transition");
      setError(null);
      return;
    }
    if (reloadPendingRef.current) {
      reloadPendingRef.current = false;
      onChange(JSON.stringify(payload.settings));
    }
    setNotCurrent(null);
    setDetails(payload);
    setError(null);
  });

  useEffect(() => {
    if (!details || initializedRef.current) return;
    initializedRef.current = true;
    if (forceApplyRef.current || isEmptyTransitionSettings(settings)) {
      forceApplyRef.current = false;
      onChange(JSON.stringify(details.settings));
    }
  }, [details, settings, onChange]);

  const parsed = parseTransitionSettings(settings);

  const reload = () => {
    reloadPendingRef.current = true;
    forceApplyRef.current = false;
    setError(null);
    setLoading(true);
    send({ type: "transitionSettings", transition: transitionName, instance: instanceId });
  };

  return (
    <>
      <div className="sdpi-heading">Transition settings</div>
      <p className="transition-note">
        {details
          ? `${details.transition} · ${details.kind}${details.fixed ? " · fixed duration" : ""}${details.configurable ? "" : " · not configurable"}`
          : transitionName || "Current transition"}
      </p>
      {loading && <p className="transition-note">Loading OBS values…</p>}
      {error && <p className="caution">{error}</p>}
      {notCurrent && (
        <p className="caution">
          OBS only exposes settings for the current transition ({notCurrent}). Select{" "}
          {transitionName || "this transition"} in OBS to load its values.
        </p>
      )}
      {parsed === null && !loading && (
        <p className="caution">Saved settings are not a JSON object. Reload from OBS to replace them.</p>
      )}
      {parsed && (notCurrent === null || Object.keys(parsed).length > 0) && (
        <TransitionSettingsFields value={parsed} onChange={(next) => onChange(JSON.stringify(next))} />
      )}
      <div className="sdpi-item">
        <div className="sdpi-item-label">OBS values</div>
        <button type="button" className="sdpi-item-value" onClick={reload}>
          Reload from OBS
        </button>
      </div>
    </>
  );
}

function TransitionSettingsFields({
  value,
  onChange
}: {
  value: Record<string, unknown>;
  onChange: (value: Record<string, unknown>) => void;
}) {
  const entries = Object.entries(value);
  if (entries.length === 0) {
    return <p className="transition-note">This transition has no configurable values.</p>;
  }
  return (
    <>
      {entries.map(([key, child]) => (
        <TransitionSettingField
          key={key}
          name={key}
          value={child}
          onChange={(next) => onChange({ ...value, [key]: next })}
        />
      ))}
    </>
  );
}

function TransitionSettingField({
  name,
  value,
  onChange
}: {
  name: string;
  value: unknown;
  onChange: (value: unknown) => void;
}) {
  const id = useId();

  if (isSettingObject(value)) {
    return (
      <div className="transition-settings-object">
        <div className="transition-settings-label">{humanizeTransitionSetting(name)}</div>
        {Object.entries(value).map(([key, child]) => (
          <TransitionSettingField
            key={key}
            name={key}
            value={child}
            onChange={(next) => onChange({ ...value, [key]: next })}
          />
        ))}
      </div>
    );
  }

  if (Array.isArray(value)) {
    return (
      <div className="transition-settings-array">
        <div className="transition-settings-label">{humanizeTransitionSetting(name)}</div>
        {value.map((child, index) => (
          <div className="transition-settings-array-row" key={index}>
            <TransitionSettingField
              name={`${humanizeTransitionSetting(name)} ${index + 1}`}
              value={child}
              onChange={(next) => onChange(value.map((item, itemIndex) => (itemIndex === index ? next : item)))}
            />
            <button
              type="button"
              className="transition-settings-remove"
              onClick={() => onChange(value.filter((_, itemIndex) => itemIndex !== index))}
            >
              Remove
            </button>
          </div>
        ))}
        <button
          type="button"
          className="transition-settings-add"
          onClick={() => onChange([...value, emptySetting(value[0])])}
        >
          Add
        </button>
      </div>
    );
  }

  if (typeof value === "boolean") {
    return (
      <div type="checkbox" className="sdpi-item">
        <div className="sdpi-item-label">{humanizeTransitionSetting(name)}</div>
        <input
          id={id}
          className="sdpi-item-value"
          type="checkbox"
          checked={value}
          onChange={(event) => onChange(event.target.checked)}
        />
        <label htmlFor={id}>
          <span></span>
          {humanizeTransitionSetting(name)}
        </label>
      </div>
    );
  }

  const choices = typeof value === "number" ? TRANSITION_SETTING_CHOICES[name] : undefined;
  if (choices) {
    return (
      <div type="select" className="sdpi-item">
        <div className="sdpi-item-label">{humanizeTransitionSetting(name)}</div>
        <select
          className="sdpi-item-value select"
          value={String(value)}
          onChange={(event) => onChange(Number(event.target.value))}
        >
          {choices.map((choice) => (
            <option key={choice.value} value={choice.value}>
              {choice.label}
            </option>
          ))}
        </select>
      </div>
    );
  }

  if (typeof value === "number") {
    return (
      <div className="sdpi-item">
        <div className="sdpi-item-label">{humanizeTransitionSetting(name)}</div>
        <input
          className="sdpi-item-value"
          type="number"
          step="any"
          value={value}
          onChange={(event) => onChange(Number(event.target.value))}
        />
      </div>
    );
  }

  if (typeof value === "string") {
    return (
      <div className="sdpi-item">
        <div className="sdpi-item-label">{humanizeTransitionSetting(name)}</div>
        <input
          className="sdpi-item-value"
          type={isSettingColor(value) ? "color" : "text"}
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      </div>
    );
  }

  return null;
}

function targetMode(value: TargetSelector) {
  if (value.kind === "all") return "all";
  if (value.kind === "group") return `group:${value.id}`;
  if (value.ids.length === 1) return `instance:${value.ids[0]}`;
  return "multiple";
}

function selectorFromMode(mode: string, selected: string[]): TargetSelector {
  if (mode === "all") return { kind: "all" };
  if (mode === "multiple") return { kind: "instances", ids: selected };
  if (mode.startsWith("group:")) return { kind: "group", id: mode.slice("group:".length) };
  if (mode.startsWith("instance:")) return { kind: "instances", ids: [mode.slice("instance:".length)] };
  return { kind: "all" };
}

function instancesForTarget(instances: InstanceConfig[], groups: TargetGroup[], target: TargetSelector) {
  if (target.kind === "group") {
    const group = groups.find((item) => item.id === target.id);
    return instances.filter((instance) => group?.members.includes(instance.id));
  }
  if (target.kind === "instances") return instances.filter((instance) => target.ids.includes(instance.id));
  return instances.filter((instance) => instance.enabled);
}

function statusColor(kind: string | undefined, fallback: string) {
  switch (kind) {
    case "connected":
      return "#3cba7a";
    case "connecting":
      return "#e2b15a";
    case "authFailed":
      return "#ef5b5b";
    case "disabled":
      return "#6d7890";
    case "unreachable":
      return "#8a4a3a";
    default:
      return fallback;
  }
}

function label(field: keyof ActionParams, kind = "") {
  if (field === "dialStep") {
    if (kind === "tbar" || kind === "balance") return "Step (%)";
    if (kind === "mediajog") return "Step (s)";
    return "Step (ms)";
  }
  const names: Partial<Record<keyof ActionParams, string>> = {
    sceneName: "Scene",
    sourceName: "Source",
    inputName: "Input",
    filterName: "Filter",
    collectionName: "Collection",
    profileName: "Profile",
    format: "Format",
    filePath: "File",
    imageWidth: "Width (px)",
    imageHeight: "Height (px)",
    imageCompressionQuality: "Quality (-1 = default)",
    hotkeyName: "Hotkey",
    hotkeyContext: "Context",
    keyId: "Key",
    chapterName: "Chapter",
    mediaAction: "Action",
    stepDb: "Step (dB)",
    requestType: "Request",
    requestData: "Data",
    batchRequests: "Batch",
    haltOnFailure: "Halt",
    transitionName: "Transition",
    transitionDurationMs: "Duration (ms)",
    overlay: "Overlay",
    projectorType: "Type",
    monitorIndex: "Monitor",
    projectorGeometry: "Geometry",
    outputName: "Output",
    monitorType: "Monitor"
  };
  return names[field] ?? field;
}
