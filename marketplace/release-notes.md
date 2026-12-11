# Release notes

## 0.3.2.0

- Fix: the Source action did nothing. OBS 30 returns `sceneItemBlendMode`,
  `sceneItemTransform.boundsType` and `sourceType` as enum names, while the
  `obs-websocket-rs` types expected numbers, so `GetSceneItemList` failed to
  decode and no scene item id was ever found. The plugin now builds on
  `obs-websocket-rs` 0.2.0, which accepts both encodings.
- Actions that do nothing now say why: a key that is not registered, or a key
  whose target selector matches no OBS instance, logs a warning instead of
  returning silently.
## 0.3.1.0

- Every action is listed again. The 2-30 action range is a Recommendation in the plugin guidelines' Grouping section, and hiding actions to reach it removed distinct functionality, so the previous release's hiding is reverted. UUIDs never changed.


## 0.3.0.0

- Marketplace compliance: the action list is now 30 entries (the guideline ceiling); hidden entries stay registered and keep their UUIDs.
- The property inspector title uses the current product name.


## 0.2.0.0


- First Marketplace release: named **OBS Remote**, DRM protection enabled (`SDKVersion: 3`),
  requires Stream Deck 7.1 or later.
- New icon set: 256/512 plugin icon, 28/56 monochrome category icon, and a 20/40 monochrome icon
  for every action instead of one shared image, plus 144 px SVG key faces.
- Behaviour, settings and action IDs are unchanged.
