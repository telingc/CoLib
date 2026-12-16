# Explore artwork

The 23 frames in the local sprite atlas come from Pixel Frog’s [Tiny Swords](https://pixelfrog-assets.itch.io/tiny-swords), **TS_old version_CC0 Licensed** (archive “Tiny Swords (Update 010)”, upload 9428013). This specific release is [CC0](https://creativecommons.org/publicdomain/zero/1.0/). Later releases have separate terms.

- Houses, towers, castles and the ruined tower come from Factions/Knights/Buildings.
- The hut and lodge are Goblin_House and Wood_Tower_Yellow from Factions/Goblins/Buildings.
- The pine and sheep sheets are Tree and HappySheep_Idle from Resources.
- The outcrop and reef sheets are Rocks_02 and Rocks_04 from Terrain/Water/Rocks.
- Mushroom, stone, shrub, fern, pumpkin and sign are Deco 02, 06, 09, 11, 13 and 17.

CoLib generates its own terrain, coastlines, paths and labels. The indexed PNG stores just the 23 used frames with their original RGBA pixels and a one-pixel edge gutter to prevent color bleed during scaling. Each entry in the adjacent JSON file records the left and top offsets, width and height in pixels. Vite embeds the atlas and frame data in both standalone HTML builds. No asset server is required.
