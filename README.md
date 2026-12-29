<div align="center">

<img src="resources/LogoBanner.png" alt="OwlTrainer" width="280">

# OwlTrainer

**A free, open-source single-player trainer for GTA VI, built for Tequila.**

One DLL · Two switchable menu layouts · 13 themes · Controller-first ·
Photo previews for vehicles and weapons

</div>

> [!WARNING]
> **OwlTrainer is made for Tequila's NATIVE version.** It is developed and
> tested only against the native build. **There is no guarantee it works on
> Tequila's classic version** — if you run classic, expect breakage.
>
> **Use only in offline story mode. Back up your saves first.**

## What is this?

OwlTrainer is a fork of [MKTrainerVI by mikakod](https://github.com/mikakod/MKTrainerVI)
(GPL-3.0-or-later), adapted to run on the Tequila native runtime and extended
with a categorised vehicle catalog with real names, photographic previews,
extra themes and powers, and a menu that fully blocks gamepad input while open
so no button leaks into the game.

## Highlights

- **Two menu layouts, switchable live** (Settings > Appearance > Menu Layout):
  - **Concept A** — dark side panel, selection pill in the theme accent,
    ON/OFF toggles, category counters, preview card, command footer.
  - **Vice** — purple gradient panel after
    [nModMenu by 33noah3](https://github.com/33noah3/nModMenu) (MIT): white
    search bar, favourite stars, thin dividers, breadcrumb, page counter.
  - All **13 themes** recolour both layouts.
- **Photo previews**: 290 of 327 vehicles and 107 of 113 weapon bases show a
  render in the card beside the list (GTADB + GTA Wiki; the rest keep a drawn
  diagram). Vehicle ratings and weapon stats appear on the card where the
  source publishes them — nothing is invented.
- **327 vehicles categorised** (no "Other" bucket), 179 with real-world names.
- **Freeze Character in Menu**: while the menu is open, no Xbox controller
  button reaches the game (XInput + SDL masking).
- **Rewind**: hold a key/combo and you or your vehicle go back along your
  path, up to 30 seconds. Adapted from
  [Octane by isolyrc](https://github.com/isolyrc/Octane) (MIT).
- **Slow-Motion Reflex** and **Gravity Gun**, with editable keyboard and
  Xbox pad use-binds (hold or toggle where it makes sense).
- **Safe Exit**: Alt+F4 / window close asks before quitting.
- **Known Locations**: 1,422 named places with teleport, plus clothes
  catalogue and scenarios embedded.
- **Radio > Station Library**: 25 stations, 929 tracks, informative list.
- Everything MKTrainerVI already had: player/world options, vehicle spawner
  with search, weapons, wardrobe, scene editor, custom radio, favourites,
  quick menu, hotkeys, 17 languages.

<!-- Screenshots: drop menu captures in docs/screenshots/ and link them here.
     Suggested: docs/screenshots/layout-concept-a.png,
     docs/screenshots/layout-vice.png, docs/screenshots/preview-card.png -->

## Installation (Tequila native)

1. Back up your saves. Close the game.
2. Download `OwlTrainer-<version>-tequila.zip` from Releases and extract it.
3. Copy `owltrainer.dll` into Tequila's mods folder. Keep only one copy
   across all loaded mod folders; remove older trainer DLLs.
4. Keep the `mods\mktrainervi\` data folder if you have one — settings and
   caches carry over.
5. Start the game in **offline story mode** on Tequila **native**.
6. Open the menu with **F11** or **RB + D-pad Left**. Check
   Settings > About shows the OwlTrainer version.

> Again: native version only. Classic is not guaranteed to work.

## Controls

- Menu: **F11** or **RB + D-pad Left**; navigate with D-pad/stick or arrows,
  confirm with A/Enter, back with B/Esc.
- While the menu is open the game receives no gamepad input at all
  (Freeze Character in Menu, on by default).
- Powers have editable use-binds for keyboard and Xbox pad under
  Player > Superpowers. Defaults: Rewind **R** / **LB+B** (hold),
  Slow-Motion Reflex **Alt** / **R3**, Gravity Gun grab **Right Mouse** /
  **LT**, throw **Left Mouse** / **RT**.

## Building from source

See [BUILDING.md](BUILDING.md). Short version: Rust, target
`x86_64-pc-windows-gnu`, core with features `local_vehicles,shipped` and the
vehicle catalog in `resources/`, then the loader with feature `embed`.

## Credits and license

OwlTrainer is licensed under **GPL-3.0-or-later**; see [LICENSE](LICENSE).
It stands on a lot of community work — full credits and license texts are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), including:

- **MKTrainerVI by mikakod** — the trainer this is a fork of (GPL-3.0-or-later)
- **robin00795** — real vehicle names (gta6-real-car-logos)
- **Alexr03** — x3GPS converted-image detection (MIT)
- **ACDevkit / Kerosene** and **Riptide** — research and superpowers (MIT)
- **IkBrian** — VI Trainer gravity gun (MIT)
- **hamzahadu** — SafeExit (MIT)
- **isolyrc** — Octane rewind (MIT)
- **33noah3** — nModMenu Vice layout (MIT)
- **GTADB** (gtadb.net / gtadb.org) — preview renders, ratings, stats, radio
  data and landmark locations
- **GTA Wiki contributors** (gta.fandom.com) — preview images and tracklists

Vehicle and weapon preview images are renders/screenshots of Rockstar Games
material, included for identification in a free fan project. OwlTrainer is
an unofficial fan project, not affiliated with or endorsed by Rockstar Games
or Take-Two Interactive. Grand Theft Auto and GTA are trademarks of Take-Two
Interactive.

---

## Português

O **OwlTrainer** é um trainer gratuito e de código aberto para o GTA VI,
feito para o **Tequila na versão NATIVA**. Na versão clássica **não há
garantia de funcionar** — o desenvolvimento e os testes são só na nativa.

É um fork do MKTrainerVI (mikakod, GPL-3.0), com catálogo de 327 veículos
categorizados e nomes reais, fotos de preview de carros e armas, dois
layouts de menu alternáveis (Conceito A e Vice), 13 temas, bloqueio total
do controle com o menu aberto, Rewind, Slow-Motion Reflex, Gravity Gun e
Safe Exit.

**Instalação:** faça backup dos saves, feche o jogo, copie o
`owltrainer.dll` para a pasta de mods do Tequila (uma cópia só), abra o jogo
em **modo história offline** na versão **nativa** e aperte **F11** ou
**RB + D-pad Esquerda**.

Créditos completos em [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Projeto de fã, sem afiliação com a Rockstar Games ou a Take-Two Interactive.
