# Third-Party Notices

## OwlTrainer

OwlTrainer is a fork of **MKTrainerVI by mikakod**
(<https://github.com/mikakod/MKTrainerVI>), Copyright (C) 2026 mikakod and
contributors, licensed under GPL-3.0-or-later. The original creator keeps all
credit for the trainer; OwlTrainer adds Tequila-native support, a categorised
vehicle catalog with real names, extra themes, a new logo and menu input
freezing. The notices below from MKTrainerVI are preserved in full.

Real vehicle names for 179 models come from **gta6-real-car-logos by
robin00795** (<https://github.com/robin00795/gta6-real-car-logos>,
docs/VEHICLES.md). That repository carries no license file; the names are
credited here and in the in-game About page. Converted-image recognition
follows **x3GPS by Alexr03** (MIT, see its section below).

MKTrainerVI is Copyright (C) 2026 mikakod and contributors and is licensed
under the GNU General Public License, version 3 or later (GPL-3.0-or-later).
The full license text is in [LICENSE](LICENSE).

MKTrainerVI incorporates research, data, and select features inspired by or
adapted from several community projects. This file collects the notices and
license texts for the projects whose code, research, or data is used by
MKTrainerVI or shipped with it.

Using this code? MKTrainerVI is created by mikakod and contributors and
licensed under GPL-3.0-or-later. If you use or adapt it, keep the author
credits and these notices, including worldsmith by worldsmithh, Kerosene,
openrage, and gtadb.org. Release your changes under the same license and see
[LICENSE](LICENSE) for the full terms. The WorldSmith attribution term below
applies to any fork or adaptation that keeps its code or art.

## WorldSmithTrainer

MKTrainerVI includes research and select features inspired by or adapted from
WorldSmithTrainer by **worldsmithh and the worldsmith contributors**.

- Source: <https://github.com/worldsmithh/WorldSmithTrainerVI>
- License: GPL-3.0-or-later (see [LICENSE](LICENSE))

Additional term (GPL-3.0 section 7(b), preservation of author attributions):
every copy, fork, port, translation, adaptation, or other work that takes code,
addresses, signatures, methods, or texts from WorldSmithTrainer must keep this
notice and must visibly credit **"worldsmith by worldsmithh"** in its
documentation and in its about / credits text, including any in-game credits
screen.

## Kerosene

MKTrainerVI also builds on Kerosene by **ACDevkit** and the Kerosene
contributors, using their research, native information and catalog data.
The Public controls use item and preset IDs, action IDs, groupings and a
small set of police vehicle selections. The Public clothing, scenario,
police vehicle and weapon labels are trainer descriptions. The MIT license below applies to
Kerosene's contributions. It does not license the underlying game assets.

- Source: <https://github.com/ACDevkit/Kerosene>
- Project page: <https://kerosene.gg>
- License: MIT

```text
MIT License

Copyright (c) 2026 ACDevkit and the Kerosene contributors (https://github.com/ACDevkit/Kerosene, https://kerosene.gg)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## openrage

Native names, hashes, and the semantics behind the law, character-condition,
and world-clock calls in `core/` come from openrage's merged script table. No openrage code is included.

- Source: <https://github.com/ragetools/openrage>
- License: MIT

```text
MIT License

Copyright (c) 2026 OpenRage contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## GTA VI Landmarks Data (gtadb)

`resources/shipped/locations.txt` is derived from **"GTA VI Landmarks Data"**
by **gtadb.org and contributors**.

- Source: <https://map.gtadb.org>
- License: Creative Commons Attribution 4.0 International (CC BY 4.0)
- License text: <https://creativecommons.org/licenses/by/4.0/>
- Changes: reformatted; regions and categories added; only places with a
  position kept. Positions are community-placed and approximate until checked
  in game.

## Local name matching

The trainer implements the public-domain MurmurHash3 algorithm by Austin
Appleby for matching user-supplied names to model identifiers. The local
index is generated on the user's machine.

## Rust dependencies

The runtime uses [windows-sys and windows-link](https://github.com/microsoft/windows-rs).
Their MIT notice follows. [png](https://github.com/image-rs/image-png)
and [toml](https://github.com/toml-rs/toml) are build dependencies.

```text
MIT License

Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE
```

## x3GPS

Converted-image recognition and the fallback script tick follow x3GPS by
**Alexr03**: recognising a runner's converted, larger copy of the title by
its code rather than its image size, the "start a route" code probe, the
PLAYER_PED_ID handler address, and the frequently called natives used for
a standalone tick (with their stolen prologue lengths and hashes). The MIT
license below applies to x3GPS's contributions.

- Source: <https://github.com/Alexr03/x3GPS>
- License: MIT

```text
MIT License

Copyright (c) 2026 Alexr03

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Riptide / Kerosene (XInput import patching approach)

The total controller block while the menu is open (OwlTrainer 0.1.2) patches
loaded modules' XInputGetState/XInputGetStateEx import slots, following the
approach in Riptide's pads.cpp (https://github.com/Dev-gu/Riptide), itself
based on Kerosene (https://github.com/ACDevkit/Kerosene). MIT License,
Copyright (c) 2026 ACDevkit and the Kerosene contributors. The MIT permission
notice above (x3GPS section) applies with that copyright line.

## OwlTrainer 0.2 additions

- **Superpowers** (Super Jump, Dash, Seismic Slam, Shockwave Burst,
  Slow-Motion Reflex, Feather Fall) port concepts and values from
  **Riptide** (https://github.com/Dev-gu/Riptide), itself based on
  **Kerosene by ACDevkit** (https://github.com/ACDevkit/Kerosene).
  MIT License, Copyright (c) 2026 ACDevkit and the Kerosene contributors.
- **Gravity Gun** ports the grab/carry/throw logic of **VI Trainer by
  IkBrian** (https://github.com/IkBrian/VI-Trainer). MIT License,
  Copyright (c) 2026 IkBrian.
- **Safe Exit** adapts the close-interception idea of **SafeExit by
  hamzahadu** (https://github.com/hamzahadu/SafeExit). MIT License,
  Copyright (c) 2026 hamzahadu.
- **Rewind** (OwlTrainer 0.3) adapts the rewind tape, moment
  interpolation, quaternion rotation, refusal list, mission-flag probe,
  damage mend and landing wait of **Octane by isolyrc**
  (https://github.com/isolyrc/Octane), `src/rewind.cpp` and
  `src/rewind_logic.h`. MIT License, Copyright (c) 2026 isolyrc.
  Integration (natives, binds, menu, settings) is OwlTrainer's own; no
  ViceHook/VISE code is included. Shockwave Burst was removed in 0.3;
  the Riptide/Kerosene credit above stands for the remaining
  Slow-Motion Reflex.

The MIT permission notice in the x3GPS section above applies to each of
these with its own copyright line. OwlTrainer itself remains based on
**MKTrainerVI by mikakod** (GPL-3.0-or-later), with vehicle real names by
**robin00795** and converted-image detection after **x3GPS by Alexr03**.

## Octane (Rewind)

```text
MIT License

Copyright (c) 2026 isolyrc

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## OwlTrainer 0.4 additions

- **Vice menu layout** adapts the visual style of **nModMenu by 33noah3**
  (https://github.com/33noah3/nModMenu): purple gradient bands, white
  search bar, white selection bar, breadcrumb, page counter and footer
  prompts. MIT License, Copyright (c) 33noah3. The drawing code is
  OwlTrainer's own; no nModMenu code is included. The MIT permission
  notice in the x3GPS section above applies with that copyright line.
- **Vehicle and weapon preview renders**: GTADB (https://gtadb.net),
  227 vehicle renders and 82 weapon posters; GTA Wiki
  (https://gta.fandom.com) contributors, 63 vehicle and 53 weapon images
  completing the set. gtadb.net declares no reuse licence (the CC BY 4.0
  often cited is gtadb.org, a different site); GTA Wiki text is CC BY-SA
  and its game images are hosted under fair use. The renders/images
  themselves are Rockstar Games material. Credited here and in About;
  personal/fan use.
- **Vehicle ratings, weapon stats/components and radio data**: GTADB
  (gtadb.net) native-ratings, weapon-customization and music pages, and
  GTA Wiki (gta.fandom.com) contributors for the radio tracklists.
  Facts archived with credit; game data is Rockstar Games material.
  Name-matched entries are probable, not hash-confirmed, and missing
  fields are shown as missing, never invented.
- Credits that already stood remain in full above: **MKTrainerVI by
  mikakod** (GPL-3.0-or-later), **robin00795/gta6-real-car-logos** vehicle
  real names, **x3GPS by Alexr03** (MIT), **Riptide/Kerosene by
  ACDevkit** (MIT), **VI Trainer by IkBrian** (MIT), **SafeExit by
  hamzahadu** (MIT), **Octane by isolyrc** (MIT), worldsmith by
  worldsmithh, Kerosene, openrage and gtadb.org (CC BY 4.0).
