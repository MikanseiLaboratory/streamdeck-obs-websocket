# OBS Remote for Stream Deck

Stream Deck plugin for any number of named OBS Studio instances.  

The latest build is on [GitHub Releases](https://github.com/MikanseiLaboratory/streamdeck-obs-websocket/releases/latest).

## Requirements

- Stream Deck 7.1+
- OBS Studio 30.2+ (bundled WebSocket server)
- Windows 10 or 11 (64-bit), macOS 13 Ventura or later

## License

[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).

## Icons and Marketplace assets

```sh
cd tools/marketplace && npm install
npm run icons     # plugin, category and per-action icons, key faces
npm run listing   # marketplace/ app icon, thumbnail and gallery
npm run check     # manifest and asset rules
```

The icon set is generated from the glyphs in `crates/multiobs-plugin/src/render.rs` and the action
IDs in `actions.rs`, so a listing can never show a key the plugin cannot draw.
