# Third-party notices

This file records third-party code, content, and models used by Finisher. Each entry
is filled in with its licence text and copied paths when the material is actually used.

## T3 Code (MIT) — vendored slices
status: used (sub-project 7E, Task 3), one slice: the Codex app-server JSON-RPC transport of
`packages/effect-codex-app-server` (`src/protocol.ts`, `src/_internal/shared.ts`) at
github.com/pingdotgg/t3code revision `5f85768394f417f5bd098ca7fe4fc41ef07a7cda`, adapted (Effect
4.0.6, Finisher's errors and framing, its own generated schemas) into
`apps/finisherd/src/agent/codex/rpc.ts`, which carries the notice below. T3's generated schema
(`src/_generated/`) is not used: `scripts/gen-codex-protocol.mjs` generates Finisher's from the
pinned Codex schema. The package has no licence of its own; the repository's root `LICENSE`
applies.

### T3 Code: MIT (`LICENSE`)
```text
MIT License

Copyright (c) 2026 T3 Tools Inc.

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

## Uncut (MIT) — skills and critic rubrics
status: planned

## PySceneDetect (BSD-3-Clause) — ported detectors
status: planned

## TransNetV2 (MIT)
status: planned

## sentrysearch (Apache-2.0) — design reference
status: planned

## thorvg (MIT AND Zlib AND FTL AND MPL-2.0; jpgd public domain) — `fin-thorvg-sys` (Lottie templates)
status: used (sub-project 6D, Task 22), built from source: the git submodule `third_party/thorvg` at
tag v1.1.3 (commit 589bc4120f2097fb1b135e552c2ef39f6581612b, released 2026-10-15), linked
statically through `fin-thorvg-sys` (whose `csrc/tvg_shim.c` is Finisher's own, MIT). Only the
Lottie loader, the CPU (software) engine, the PNG, JPEG and raw image loaders and the C API are
compiled: no JerryScript (Lottie expressions), SVG, font, WebP or media loaders, GPU engines or
savers. The compiled sources carry the licences below, in full; `third_party/native.json` pins
each text by BLAKE3:
- thorvg itself (the ThorVG project): MIT (`LICENSE`);
- RapidJSON (header-only, under `src/loaders/lottie/rapidjson/`; THL A29 Limited, a Tencent
  company, and Milo Yip), the Lottie loader's JSON parser: MIT (its `LICENSE`, as thorvg ships
  it). Its `msinttypes/` headers (BSD-3-Clause, Alexander Chemeris) are included only by MSVC
  older than 2013 and `uri.h` (IBM) by no compiled file, so neither is in the build;
- LodePNG (Lode Vandevenne), the PNG loader (`src/loaders/png/tvgLodePng.cpp`,
  `tvgLodePngUtil.cpp`): Zlib. thorvg's copy is altered from the original LodePNG 20200306
  (marked by the ThorVG header on each file);
- jpgd (Richard Geldreich), the JPEG loader (`src/loaders/jpg/tvgJpgd.cpp`): offered as public
  domain or Apache-2.0; thorvg, and so Finisher, use it under the public-domain terms;
- the scan converter in `src/renderer/cpu_engine/tvgSwRle.cpp`, derived from FreeType's
  `ftgrays.c`: the FreeType License (FTL). As FTL §2 asks of binary distributions: **portions of
  this software are based in part on the work of the FreeType Team** (copyright © 1996-2002,
  2006 The FreeType Project, `https://www.freetype.org`);
- the cubic-Bézier easing in `src/loaders/lottie/tvgLottieInterpolator.cpp`: MPL-2.0, unmodified
  (its source, as MPL-2.0 §3.2 asks: Finisher's copy is listed under "MPL-2.0 §3.2" in
  `THIRD_PARTY_NOTICES.md`; the copy inside dotlottie-web is linked in the dotlottie-web section).

### thorvg: MIT (`LICENSE`)
```text
MIT License

Copyright (c) 2020 - 2026 ThorVG Project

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

### thorvg: RapidJSON's MIT licence (`src/loaders/lottie/rapidjson/LICENSE`)
```text
# RapidJSON
# Included with the ThorVG build options -Dloaders="lottie" (default).
# This component is enabled when THORVG_LOTTIE_LOADER_SUPPORT is set to 1.
 
Copyright (C) 2015 THL A29 Limited, a Tencent company, and Milo Yip. All rights reserved.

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

### thorvg: LodePNG's Zlib licence (`src/loaders/png/tvgLodePng.cpp`, `tvgLodePngUtil.cpp`)
```text
LodePNG version 20200306

Copyright (c) 2005-2020 Lode Vandevenne

This software is provided 'as-is', without any express or implied
warranty. In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

  1. The origin of this software must not be misrepresented; you must not
  claim that you wrote the original software. If you use this software
  in a product, an acknowledgment in the product documentation would be
  appreciated but is not required.

  2. Altered source versions must be plainly marked as such, and must not be
  misrepresented as being the original software.

  3. This notice may not be removed or altered from any sourcedistribution.
```

### thorvg: jpgd's terms (`src/loaders/jpg/tvgJpgd.cpp`)
```text
Originally dual-licensed by Richard Geldreich <richgel99@gmail.com> between 1994-2020.
Public Domain or Apache License 2.0.
ThorVG uses it under the Public Domain terms.
```

### thorvg: the FreeType License (`src/renderer/cpu_engine/tvgSwRle.cpp`)
```text
                  The FreeType Project LICENSE
                  ----------------------------

                          2006-Jan-27

                  Copyright 1996-2002, 2006 by
        David Turner, Robert Wilhelm, and Werner Lemberg



Introduction
============

The FreeType  Project is distributed in  several archive packages;
some of them may contain, in addition to the FreeType font engine,
various tools and  contributions which rely on, or  relate to, the
FreeType Project.

This  license applies  to all  files found  in such  packages, and
which do not  fall under their own explicit  license.  The license
affects  thus  the  FreeType   font  engine,  the  test  programs,
documentation and makefiles, at the very least.

This  license   was  inspired  by  the  BSD,   Artistic,  and  IJG
(Independent JPEG  Group) licenses, which  all encourage inclusion
and  use of  free  software in  commercial  and freeware  products
alike.  As a consequence, its main points are that:

  o We don't promise that this software works. However, we will be
    interested in any kind of bug reports. (`as is' distribution)

  o You can  use this software for whatever you  want, in parts or
     full form, without having to pay us. (`royalty-free' usage)

   o You may not pretend that  you wrote this software.  If you use
     it, or  only parts of it,  in a program,  you must acknowledge
    somewhere  in  your  documentation  that  you  have  used  the
    FreeType code. (`credits')

We  specifically  permit  and  encourage  the  inclusion  of  this
software, with  or without modifications,  in commercial products.
We  disclaim  all warranties  covering  The  FreeType Project  and
assume no liability related to The FreeType Project.


 Finally,  many  people  asked  us  for  a  preferred  form  for  a
 credit/disclaimer to use in compliance with this license.  We thus
encourage you to use the following text:

  """
   Portions of this software are copyright � <year> The FreeType
   Project (www.freetype.org).  All rights reserved.
  """

 Please replace <year> with the value from the FreeType version you
 actually use.

Legal Terms
===========

0. Definitions
--------------

  Throughout this license,  the terms `package', `FreeType Project',
  and  `FreeType  archive' refer  to  the  set  of files  originally
  distributed  by the  authors  (David Turner,  Robert Wilhelm,  and
  Werner Lemberg) as the `FreeType Project', be they named as alpha,
  beta or final release.

  `You' refers to  the licensee, or person using  the project, where
  `using' is a generic term including compiling the project's source
  code as  well as linking it  to form a  `program' or `executable'.
  This  program is  referred to  as  `a program  using the  FreeType
  engine'.

  This  license applies  to all  files distributed  in  the original
  FreeType  Project,   including  all  source   code,  binaries  and
  documentation,  unless  otherwise  stated   in  the  file  in  its
  original, unmodified form as  distributed in the original archive.
  If you are  unsure whether or not a particular  file is covered by
  this license, you must contact us to verify this.

  The FreeType  Project is copyright (C) 1996-2000  by David Turner,
  Robert Wilhelm, and Werner Lemberg.  All rights reserved except as
  specified below.

1. No Warranty
--------------

  THE FREETYPE PROJECT  IS PROVIDED `AS IS' WITHOUT  WARRANTY OF ANY
  KIND, EITHER  EXPRESS OR IMPLIED,  INCLUDING, BUT NOT  LIMITED TO,
  WARRANTIES  OF  MERCHANTABILITY   AND  FITNESS  FOR  A  PARTICULAR
  PURPOSE.  IN NO EVENT WILL ANY OF THE AUTHORS OR COPYRIGHT HOLDERS
  BE LIABLE  FOR ANY DAMAGES CAUSED  BY THE USE OR  THE INABILITY TO
  USE, OF THE FREETYPE PROJECT.

2. Redistribution
-----------------

  This  license  grants  a  worldwide, royalty-free,  perpetual  and
  irrevocable right  and license to use,  execute, perform, compile,
  display,  copy,   create  derivative  works   of,  distribute  and
  sublicense the  FreeType Project (in  both source and  object code
  forms)  and  derivative works  thereof  for  any  purpose; and  to
  authorize others  to exercise  some or all  of the  rights granted
  herein, subject to the following conditions:

   o Redistribution of  source code  must retain this  license file
     (`FTL.TXT') unaltered; any  additions, deletions or changes to
     the original  files must be clearly  indicated in accompanying
     documentation.   The  copyright   notices  of  the  unaltered,
     original  files must  be  preserved in  all  copies of  source
     files.

   o Redistribution in binary form must provide a  disclaimer  that
     states  that  the software is based in part of the work of the
     FreeType Team,  in  the  distribution  documentation.  We also
     encourage you to put an URL to the FreeType web page  in  your
     documentation, though this isn't mandatory.

 These conditions  apply to any  software derived from or  based on
 the FreeType Project,  not just the unmodified files.   If you use
 our work, you  must acknowledge us.  However, no  fee need be paid
 to us.

3. Advertising
--------------

 Neither the  FreeType authors and  contributors nor you  shall use
 the name of the  other for commercial, advertising, or promotional
 purposes without specific prior written permission.

 We suggest,  but do not require, that  you use one or  more of the
 following phrases to refer  to this software in your documentation
 or advertising  materials: `FreeType Project',  `FreeType Engine',
 `FreeType library', or `FreeType Distribution'.

 As  you have  not signed  this license,  you are  not  required to
 accept  it.   However,  as  the FreeType  Project  is  copyrighted
 material, only  this license, or  another one contracted  with the
 authors, grants you  the right to use, distribute,  and modify it.
 Therefore,  by  using,  distributing,  or modifying  the  FreeType
 Project, you indicate that you understand and accept all the terms
 of this license.

4. Contacts
-----------

 There are two mailing lists related to FreeType:

   o freetype@nongnu.org

     Discusses general use and applications of FreeType, as well as
     future and  wanted additions to the  library and distribution.
     If  you are looking  for support,  start in  this list  if you
     haven't found anything to help you in the documentation.

   o freetype-devel@nongnu.org

     Discusses bugs,  as well  as engine internals,  design issues,
     specific licenses, porting, etc.

 Our home page can be found at

   http://www.freetype.org
```

### thorvg: MPL-2.0 (`src/loaders/lottie/tvgLottieInterpolator.cpp`)
The file's notice:
```text
/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */
```
The Mozilla Public License 2.0, in full:
```text
Mozilla Public License Version 2.0
==================================

1. Definitions
--------------

1.1. "Contributor"
    means each individual or legal entity that creates, contributes to
    the creation of, or owns Covered Software.

1.2. "Contributor Version"
    means the combination of the Contributions of others (if any) used
    by a Contributor and that particular Contributor's Contribution.

1.3. "Contribution"
    means Covered Software of a particular Contributor.

1.4. "Covered Software"
    means Source Code Form to which the initial Contributor has attached
    the notice in Exhibit A, the Executable Form of such Source Code
    Form, and Modifications of such Source Code Form, in each case
    including portions thereof.

1.5. "Incompatible With Secondary Licenses"
    means

    (a) that the initial Contributor has attached the notice described
        in Exhibit B to the Covered Software; or

    (b) that the Covered Software was made available under the terms of
        version 1.1 or earlier of the License, but not also under the
        terms of a Secondary License.

1.6. "Executable Form"
    means any form of the work other than Source Code Form.

1.7. "Larger Work"
    means a work that combines Covered Software with other material, in 
    a separate file or files, that is not Covered Software.

1.8. "License"
    means this document.

1.9. "Licensable"
    means having the right to grant, to the maximum extent possible,
    whether at the time of the initial grant or subsequently, any and
    all of the rights conveyed by this License.

1.10. "Modifications"
    means any of the following:

    (a) any file in Source Code Form that results from an addition to,
        deletion from, or modification of the contents of Covered
        Software; or

    (b) any new file in Source Code Form that contains any Covered
        Software.

1.11. "Patent Claims" of a Contributor
    means any patent claim(s), including without limitation, method,
    process, and apparatus claims, in any patent Licensable by such
    Contributor that would be infringed, but for the grant of the
    License, by the making, using, selling, offering for sale, having
    made, import, or transfer of either its Contributions or its
    Contributor Version.

1.12. "Secondary License"
    means either the GNU General Public License, Version 2.0, the GNU
    Lesser General Public License, Version 2.1, the GNU Affero General
    Public License, Version 3.0, or any later versions of those
    licenses.

1.13. "Source Code Form"
    means the form of the work preferred for making modifications.

1.14. "You" (or "Your")
    means an individual or a legal entity exercising rights under this
    License. For legal entities, "You" includes any entity that
    controls, is controlled by, or is under common control with You. For
    purposes of this definition, "control" means (a) the power, direct
    or indirect, to cause the direction or management of such entity,
    whether by contract or otherwise, or (b) ownership of more than
    fifty percent (50%) of the outstanding shares or beneficial
    ownership of such entity.

2. License Grants and Conditions
--------------------------------

2.1. Grants

Each Contributor hereby grants You a world-wide, royalty-free,
non-exclusive license:

(a) under intellectual property rights (other than patent or trademark)
    Licensable by such Contributor to use, reproduce, make available,
    modify, display, perform, distribute, and otherwise exploit its
    Contributions, either on an unmodified basis, with Modifications, or
    as part of a Larger Work; and

(b) under Patent Claims of such Contributor to make, use, sell, offer
    for sale, have made, import, and otherwise transfer either its
    Contributions or its Contributor Version.

2.2. Effective Date

The licenses granted in Section 2.1 with respect to any Contribution
become effective for each Contribution on the date the Contributor first
distributes such Contribution.

2.3. Limitations on Grant Scope

The licenses granted in this Section 2 are the only rights granted under
this License. No additional rights or licenses will be implied from the
distribution or licensing of Covered Software under this License.
Notwithstanding Section 2.1(b) above, no patent license is granted by a
Contributor:

(a) for any code that a Contributor has removed from Covered Software;
    or

(b) for infringements caused by: (i) Your and any other third party's
    modifications of Covered Software, or (ii) the combination of its
    Contributions with other software (except as part of its Contributor
    Version); or

(c) under Patent Claims infringed by Covered Software in the absence of
    its Contributions.

This License does not grant any rights in the trademarks, service marks,
or logos of any Contributor (except as may be necessary to comply with
the notice requirements in Section 3.4).

2.4. Subsequent Licenses

No Contributor makes additional grants as a result of Your choice to
distribute the Covered Software under a subsequent version of this
License (see Section 10.2) or under the terms of a Secondary License (if
permitted under the terms of Section 3.3).

2.5. Representation

Each Contributor represents that the Contributor believes its
Contributions are its original creation(s) or it has sufficient rights
to grant the rights to its Contributions conveyed by this License.

2.6. Fair Use

This License is not intended to limit any rights You have under
applicable copyright doctrines of fair use, fair dealing, or other
equivalents.

2.7. Conditions

Sections 3.1, 3.2, 3.3, and 3.4 are conditions of the licenses granted
in Section 2.1.

3. Responsibilities
-------------------

3.1. Distribution of Source Form

All distribution of Covered Software in Source Code Form, including any
Modifications that You create or to which You contribute, must be under
the terms of this License. You must inform recipients that the Source
Code Form of the Covered Software is governed by the terms of this
License, and how they can obtain a copy of this License. You may not
attempt to alter or restrict the recipients' rights in the Source Code
Form.

3.2. Distribution of Executable Form

If You distribute Covered Software in Executable Form then:

(a) such Covered Software must also be made available in Source Code
    Form, as described in Section 3.1, and You must inform recipients of
    the Executable Form how they can obtain a copy of such Source Code
    Form by reasonable means in a timely manner, at a charge no more
    than the cost of distribution to the recipient; and

(b) You may distribute such Executable Form under the terms of this
    License, or sublicense it under different terms, provided that the
    license for the Executable Form does not attempt to limit or alter
    the recipients' rights in the Source Code Form under this License.

3.3. Distribution of a Larger Work

You may create and distribute a Larger Work under terms of Your choice,
provided that You also comply with the requirements of this License for
the Covered Software. If the Larger Work is a combination of Covered
Software with a work governed by one or more Secondary Licenses, and the
Covered Software is not Incompatible With Secondary Licenses, this
License permits You to additionally distribute such Covered Software
under the terms of such Secondary License(s), so that the recipient of
the Larger Work may, at their option, further distribute the Covered
Software under the terms of either this License or such Secondary
License(s).

3.4. Notices

You may not remove or alter the substance of any license notices
(including copyright notices, patent notices, disclaimers of warranty,
or limitations of liability) contained within the Source Code Form of
the Covered Software, except that You may alter any license notices to
the extent required to remedy known factual inaccuracies.

3.5. Application of Additional Terms

You may choose to offer, and to charge a fee for, warranty, support,
indemnity or liability obligations to one or more recipients of Covered
Software. However, You may do so only on Your own behalf, and not on
behalf of any Contributor. You must make it absolutely clear that any
such warranty, support, indemnity, or liability obligation is offered by
You alone, and You hereby agree to indemnify every Contributor for any
liability incurred by such Contributor as a result of warranty, support,
indemnity or liability terms You offer. You may include additional
disclaimers of warranty and limitations of liability specific to any
jurisdiction.

4. Inability to Comply Due to Statute or Regulation
---------------------------------------------------

If it is impossible for You to comply with any of the terms of this
License with respect to some or all of the Covered Software due to
statute, judicial order, or regulation then You must: (a) comply with
the terms of this License to the maximum extent possible; and (b)
describe the limitations and the code they affect. Such description must
be placed in a text file included with all distributions of the Covered
Software under this License. Except to the extent prohibited by statute
or regulation, such description must be sufficiently detailed for a
recipient of ordinary skill to be able to understand it.

5. Termination
--------------

5.1. The rights granted under this License will terminate automatically
if You fail to comply with any of its terms. However, if You become
compliant, then the rights granted under this License from a particular
Contributor are reinstated (a) provisionally, unless and until such
Contributor explicitly and finally terminates Your grants, and (b) on an
ongoing basis, if such Contributor fails to notify You of the
non-compliance by some reasonable means prior to 60 days after You have
come back into compliance. Moreover, Your grants from a particular
Contributor are reinstated on an ongoing basis if such Contributor
notifies You of the non-compliance by some reasonable means, this is the
first time You have received notice of non-compliance with this License
from such Contributor, and You become compliant prior to 30 days after
Your receipt of the notice.

5.2. If You initiate litigation against any entity by asserting a patent
infringement claim (excluding declaratory judgment actions,
counter-claims, and cross-claims) alleging that a Contributor Version
directly or indirectly infringes any patent, then the rights granted to
You by any and all Contributors for the Covered Software under Section
2.1 of this License shall terminate.

5.3. In the event of termination under Sections 5.1 or 5.2 above, all
end user license agreements (excluding distributors and resellers) which
have been validly granted by You or Your distributors under this License
prior to termination shall survive termination.

************************************************************************
*                                                                      *
*  6. Disclaimer of Warranty                                           *
*  -------------------------                                           *
*                                                                      *
*  Covered Software is provided under this License on an "as is"       *
*  basis, without warranty of any kind, either expressed, implied, or  *
*  statutory, including, without limitation, warranties that the       *
*  Covered Software is free of defects, merchantable, fit for a        *
*  particular purpose or non-infringing. The entire risk as to the     *
*  quality and performance of the Covered Software is with You.        *
*  Should any Covered Software prove defective in any respect, You     *
*  (not any Contributor) assume the cost of any necessary servicing,   *
*  repair, or correction. This disclaimer of warranty constitutes an   *
*  essential part of this License. No use of any Covered Software is   *
*  authorized under this License except under this disclaimer.         *
*                                                                      *
************************************************************************

************************************************************************
*                                                                      *
*  7. Limitation of Liability                                          *
*  --------------------------                                          *
*                                                                      *
*  Under no circumstances and under no legal theory, whether tort      *
*  (including negligence), contract, or otherwise, shall any           *
*  Contributor, or anyone who distributes Covered Software as          *
*  permitted above, be liable to You for any direct, indirect,         *
*  special, incidental, or consequential damages of any character      *
*  including, without limitation, damages for lost profits, loss of    *
*  goodwill, work stoppage, computer failure or malfunction, or any    *
*  and all other commercial damages or losses, even if such party      *
*  shall have been informed of the possibility of such damages. This   *
*  limitation of liability shall not apply to liability for death or   *
*  personal injury resulting from such party's negligence to the       *
*  extent applicable law prohibits such limitation. Some               *
*  jurisdictions do not allow the exclusion or limitation of           *
*  incidental or consequential damages, so this exclusion and          *
*  limitation may not apply to You.                                    *
*                                                                      *
************************************************************************

8. Litigation
-------------

Any litigation relating to this License may be brought only in the
courts of a jurisdiction where the defendant maintains its principal
place of business and such litigation shall be governed by laws of that
jurisdiction, without reference to its conflict-of-law provisions.
Nothing in this Section shall prevent a party's ability to bring
cross-claims or counter-claims.

9. Miscellaneous
----------------

This License represents the complete agreement concerning the subject
matter hereof. If any provision of this License is held to be
unenforceable, such provision shall be reformed only to the extent
necessary to make it enforceable. Any law or regulation which provides
that the language of a contract shall be construed against the drafter
shall not be used to construe this License against a Contributor.

10. Versions of the License
---------------------------

10.1. New Versions

Mozilla Foundation is the license steward. Except as provided in Section
10.3, no one other than the license steward has the right to modify or
publish new versions of this License. Each version will be given a
distinguishing version number.

10.2. Effect of New Versions

You may distribute the Covered Software under the terms of the version
of the License under which You originally received the Covered Software,
or under the terms of any subsequent version published by the license
steward.

10.3. Modified Versions

If you create software not governed by this License, and you want to
create a new license for such software, you may create and use a
modified version of this License if you rename the license and remove
any references to the name of the license steward (except to note that
such modified license differs from this License).

10.4. Distributing Source Code Form that is Incompatible With Secondary
Licenses

If You choose to distribute Source Code Form that is Incompatible With
Secondary Licenses under the terms of this version of the License, the
notice described in Exhibit B of this License must be attached.

Exhibit A - Source Code Form License Notice
-------------------------------------------

  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at http://mozilla.org/MPL/2.0/.

If it is not possible or desirable to put the notice in a particular
file, then You may include the notice in a location (such as a LICENSE
file in a relevant directory) where a recipient would be likely to look
for such a notice.

You may add additional accurate notices of copyright ownership.

Exhibit B - "Incompatible With Secondary Licenses" Notice
---------------------------------------------------------

  This Source Code Form is "Incompatible With Secondary Licenses", as
  defined by the Mozilla Public License, v. 2.0.
```

## resvg (Apache-2.0 OR MIT) — `fin-graphics` (SVG rasters and the SVG sanitiser's pre-pass)
status: used (sub-project 6D, Task 14), as Cargo dependencies, unmodified; no code is copied.
Linked only by the workers (`media.svgCheck` and looks): fin-node and fin-probe parse no SVG.
- `resvg` 0.49.0 and `usvg` 0.49.0 (Apache-2.0 OR MIT), `default-features = false`: `fin-graphics`
  takes `text` and `raster-images` (no `system-fonts`, no `memmap-fonts`);
- `tiny-skia` and `tiny-skia-path` 0.12.0 (BSD-3-Clause), with `tiny-skia`'s default `simd`
  (6D Decision 25: SVG rasters are hashed per architecture); `arrayref` 0.3.9 (BSD-2-Clause),
  `strict-num` 0.1.1 and `float-cmp` 0.9.0 (MIT), `bytemuck` (listed below);
- `roxmltree` 0.21.2 (MIT OR Apache-2.0) and `simplecss` 0.2.2 (Apache-2.0 OR MIT), also the
  pre-pass's XML and CSS parsers, `svgtypes` 0.16.2 (Apache-2.0 OR MIT), `kurbo` (listed below), `data-url` 0.3.2 and `siphasher` 1.0.4 (MIT OR Apache-2.0),
  `xmlwriter` 0.1.0 and `pico-args` 0.5.0 (MIT), `unicode-vo` 0.1.0 (MIT OR Apache-2.0);
- text: `fontdb` 0.24.0 and `harfrust` 0.12.0 (MIT) and `skrifa` 0.44 (MIT OR Apache-2.0), second
  versions beside `fin-text`'s `fontdb` 0.23, `harfrust` 0.5 and `skrifa` 0.40;
- embedded images (`raster-images`, pure Rust): `zune-jpeg` 0.5.15 and `zune-core` 0.5.3 (MIT OR
  Apache-2.0 OR Zlib), `image-webp` 0.2.4 (MIT OR Apache-2.0) with `byteorder-lite` 0.1.0 (used
  under MIT; offered under Unlicense OR MIT) and `quick-error` 2.0.1 (MIT OR Apache-2.0), `gif`
  0.14.2 and `weezl` 0.1.12 (MIT OR Apache-2.0), `color_quant` 1.1.0 and `rgb` 0.8.53 (MIT).

## dotlottie-web (MIT) — the preview's Lottie worker (`@finisher/preview`, sub-project 6F)
status: used (6F Task 17), the npm package `@lottiefiles/dotlottie-web` 0.82.1, unmodified: its
`dist/index.js`, `dist/dotlottie-player.wasm` (the software renderer) and `LICENSE` are copied as
installed into `packages/preview/dist/vendor/dotlottie-web/` (`scripts/build-preview.mjs`), with
this section, thorvg's and the Apache License 2.0 text as `NOTICES.md` beside them; no code is copied into Finisher's sources. The client
draws with it since 6F Task 18 measured its parity with native thorvg (pixel-identical, recorded in
`third_party/lottie-pair.json`; `packages/preview/src/lottie/client.json` is `enabled`), and `dist/` ships it
either way. What its wasm
bundles (6F Task 2, `third_party/preview-tools.json` `dotlottieWeb.bundledComponents`, which
`scripts/check-vendored-notices.mjs` holds to this section; versions as dotlottie-rs `e09b1967`'s
`Cargo.toml` resolves them at the release, its licence files read from each crate's published
source at that version):
- `dotlottie-web` 0.82.1 (MIT, © 2023 LottieFiles.com) and `dotlottie-rs` e09b1967 (MIT, © 2024
  LottieFiles.com): their texts below;
- `thorvg` ce12cdd0 (v1.1.3 plus one audio-only commit): the same files as Finisher's native
  thorvg above, so the same texts: MIT, RapidJSON's MIT, LodePNG's Zlib, jpgd's public-domain
  terms, the FreeType License of `tvgSwRle.cpp` and MPL-2.0 for `tvgLottieInterpolator.cpp` (its
  source, as MPL-2.0 §3.2 asks: <https://github.com/thorvg/thorvg/blob/ce12cdd0e2d1329cb1482f2893cff8df75de6b04/src/loaders/lottie/tvgLottieInterpolator.cpp>);
  and libwebp's BSD-3-Clause (compiled into this build, unlike Finisher's native thorvg), below;
- `tinyrlibc` 0.5.1 (BlueOak-1.0.0 AND BSD-3-Clause): its `LICENCES.md`, below;
- `oorandom` 11.1.5 (MIT, © 2019 Simon Heath): below;
- `nostd-printf` 0.1.4 (MIT OR Apache-2.0, taken under Apache-2.0: its text is vo-aacenc's, in
  this file and in the vendored `NOTICES.md`), which compiles Marco Paland's `printf.c` (MIT, © 2014-2019 PALANDesign): below;
- `miniz_oxide` 0.8.9 (MIT OR Zlib OR Apache-2.0), taken under Zlib: below;
- `once_cell` 1.21.4, `console_error_panic_hook` 0.1.7, `wasm-bindgen`, `js-sys`, `web-sys`,
  `rustc-hash`, `thiserror` and Rust's std (with `dlmalloc` and `hashbrown`), all MIT OR
  Apache-2.0, taken under Apache-2.0 (its text is vo-aacenc's, in this file and in the vendored `NOTICES.md`).

### dotlottie-web: MIT (`LICENSE`)
```text
MIT License

Copyright (c) 2023 LottieFiles.com

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### dotlottie-web: dotlottie-rs's MIT (`LICENSE` at `e09b1967`)
```text
MIT License

Copyright (c) 2024 LottieFiles.com

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### dotlottie-web: libwebp's BSD-3-Clause (thorvg's `src/loaders/webp/LICENSE`, the same file at v1.1.3 and `ce12cdd0`)
```text
# WebP (libwebp)
# Included with the ThorVG build options -Dloaders="webp" -Dstatic=true.
# This component is enabled when THORVG_WEBP_LOADER_SUPPORT and is set to 1.

Copyright 2012 Google Inc. All Rights Reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.

  * Neither the name of Google nor the names of its contributors may
    be used to endorse or promote products derived from this software
    without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Additional IP Rights Grant (Patents)
-------------------------------------
"This implementation" means the copyrightable works distributed by
Google as part of the WebP project.

Google hereby grants to you a perpetual, worldwide, non-exclusive,
no-charge, royalty-free, irrevocable (except as stated in this section)
patent license to make, have made, use, offer to sell, sell, import,
transfer, and otherwise run, modify and propagate the contents of this
implementation of WebP, where such license applies only to those patent
claims, both currently owned by Google and acquired in the future,
licensable by Google that are necessarily infringed by this implementation
of WebP. This grant does not include claims that would be infringed only
as a consequence of further modification of this implementation. If you or
your agent or exclusive licensee institute or order or agree to the
institution of patent litigation against any entity (including a cross-claim
or counterclaim in a lawsuit) alleging that this implementation of WebP or
any code incorporated within this implementation of WebP constitutes direct
or contributory patent infringement, or inducement of patent infringement,
then any patent rights granted to you under this License for this
implementation of WebP shall terminate as of the date such litigation is
filed.
```

### dotlottie-web: tinyrlibc's `LICENCES.md` (0.5.1: Blue Oak Model License 1.0.0, and the Regents of the University of California's BSD licence)
```text
# Blue Oak Model License

Version 1.0.0

## Purpose

This license gives everyone as much permission to work with
this software as possible, while protecting contributors
from liability.

## Acceptance

In order to receive this license, you must agree to its
rules.  The rules of this license are both obligations
under that agreement and conditions to your license.
You must not do anything with this software that triggers
a rule that you cannot or will not follow.

## Copyright

Each contributor licenses you to do everything with this
software that would otherwise infringe that contributor's
copyright in it.

## Notices

You must ensure that everyone who gets a copy of
any part of this software from you, with or without
changes, also gets the text of this license or a link to
<https://blueoakcouncil.org/license/1.0.0>.

## Excuse

If anyone notifies you in writing that you have not
complied with [Notices](#notices), you can keep your
license by taking all practical steps to comply within 30
days after the notice.  If you do not do so, your license
ends immediately.

## Patent

Each contributor licenses you to do everything with this
software that would otherwise infringe any patent claims
they can license or become able to license.

## Reliability

No contributor can revoke this license.

## No Liability

***As far as the law allows, this software comes as is,
without any warranty or condition, and no contributor
will be liable to anyone for any damages related to this
software or this license, under any kind of legal claim.***

# Copyright (c) 1990 Regents of the University of California

All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.
3. [rescinded 22 July 1999]
4. Neither the name of the University nor the names of its contributors
   may be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE REGENTS AND CONTRIBUTORS ``AS IS'' AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED.  IN NO EVENT SHALL THE REGENTS OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
```

### dotlottie-web: oorandom's MIT (`LICENSE-MIT`, 11.1.5)
```text
The MIT License (MIT)

Copyright (c) 2019 Simon Heath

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

### dotlottie-web: nostd-printf's `printf.c` (0.1.4): Marco Paland's MIT
```text
\author (c) Marco Paland (info@paland.com)
            2014-2019, PALANDesign Hannover, Germany

\license The MIT License (MIT)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

### dotlottie-web: miniz_oxide's Zlib (`LICENSE-ZLIB.md`, 0.8.9)
```text
Copyright 2013-2014 RAD Game Tools and Valve Software
Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC
Copyright (c) 2020 Frommi
Copyright (c) 2017-2024 oyvindln

This software is provided 'as-is', without any express or implied warranty. In no event will the authors be held liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim that you wrote the original software. If you use this software in a product, an acknowledgment in the product documentation would be appreciated but is not required.

2. Altered source versions must be plainly marked as such, and must not be misrepresented as being the original software.

3. This notice may not be removed or altered from any source distribution.
```

## whisper.cpp (MIT)
status: planned

## sherpa-onnx (Apache-2.0)
status: planned

## ONNX Runtime (MIT) — host-provided inference library (sub-project 8C)
status: pinned (8C Task 1), not shipped yet. Microsoft's prebuilt ONNX Runtime 1.31.0 (release
tag `v1.31.0`, commit `402979ac1bef89dcd55add41eaa7277c407599eb`, released 2026-10-09), one
shared library per platform (macOS arm64, Linux x64 and arm64, Windows x64), pinned by archive
and library SHA-256 in `third_party/onnxruntime.json` and placed by
`scripts/fetch-onnxruntime.mjs` together with the release's `LICENSE` and
`ThirdPartyNotices.txt`, which ship beside the library. When neither the release nor its forge
backup can be reached, the same library comes from NuGet's `Microsoft.ML.OnnxRuntime` 1.31.0
(same SHA-256; never for macOS, whose NuGet build differs, #791, #228); its notices are then
NuGet's copies, the Windows archive's CRLF files, so Linux gets those instead of the Linux
archive's LF ones. They are pinned separately, by SHA-256 and size, in `nuget.notices`. Analyzer plugins load it by absolute path
through the `ort` crate 2.0.0-rc.15 (`ort` and `ort-sys`, MIT OR Apache-2.0, `load-dynamic`, no
downloaded binaries; plan Decision 12). The library is MIT, "Copyright (c) Microsoft
Corporation"; its `LICENSE` (the MIT text with that notice) is placed beside it.

Its `ThirdPartyNotices.txt` (read 2026-11-16 at 1.31.0) lists the components Microsoft builds
in. None is GPL-family: Mbed TLS is offered as Apache-2.0 OR GPL-2.0-or-later and the release
"uses Mbed TLS under the Apache License 2.0"; pthreads4w is Apache-2.0; Eigen is MPL-2.0 (its
source is at `https://gitlab.com/libeigen/eigen`, and Microsoft offers the source of ONNX
Runtime's open-source components at `http://3rdpartysource.microsoft.com`); the rest are MIT,
BSD, Apache-2.0, Boost, zlib, public-domain or similar permissive licences. The notices file's
opening sentence about "libraries licensed under the GNU Lesser General Public License" is
Microsoft's boilerplate; no LGPL component is listed.

Privacy: Microsoft's official builds send telemetry to Microsoft by default (`Privacy.md` in
each archive). Finisher sets `ORT_DISABLE_TELEMETRY=1` for every analyzer job and disables
telemetry through the C API before any session is made (sub-project 8C Tasks 11 and 15).

## Speech models (sub-project 8C) — fetched at run time, never in the repository
status: pinned (8C Task 1); the bundled `@finisher/speech` (8C Task 21) names them and fetches
these weights on demand into the model store, each pinned by commit and SHA-256 in its package's
`models.lock.json` (`resources/plugins/bundled/speech/`), with a data card per model in `cards/`. Each licence was read at the pinned upstream commit.

- **Silero VAD** (`snakers4/silero-vad` v6.2.3, `silero_vad.onnx`): MIT, "Copyright (c)
  2020-present Silero Team". Used as published.
- **Parakeet-TDT 0.6B v2** (`nvidia/parakeet-tdt-0.6b-v2` at `ae9ad070`): CC BY 4.0
  (`https://creativecommons.org/licenses/by/4.0/`). Attribution: "Parakeet-TDT 0.6B v2 by NVIDIA,
  licensed under CC BY 4.0. Changes: converted from the NeMo checkpoint to ONNX (fp32) by the
  Finisher project; weights unchanged."
- **Whisper large-v3-turbo** (`openai/whisper-large-v3-turbo` at `41f01f3f`): MIT, "Copyright
  (c) 2022 OpenAI". Converted to ONNX (fp32) by the Finisher project; vocabulary files as
  published.
- **wav2vec2-base-960h** (`facebook/wav2vec2-base-960h` at `22aad52d`): Apache-2.0 (the model
  card's licence tag; the repository has no `LICENSE` or `NOTICE` file, so there is no NOTICE
  to carry). Converted from safetensors to ONNX (fp32) by the Finisher project; weights
  unchanged. Apache-2.0 §3's patent licence ends for anyone who brings a patent claim over the
  work; the licence text travels with the converted files.

The three converted models are published by the project's owner on Hugging Face, each with its
own model card and `conversion.json`: `finisher-editor/finisher-parakeet-tdt-0.6b-v2-onnx` at
`13bbdb22`, `finisher-editor/finisher-whisper-large-v3-turbo-onnx` at `fbf46977` and
`finisher-editor/finisher-wav2vec2-base-960h-onnx` at `3d182528`; the lock pins those commits and
each file's SHA-256 (`scripts/check-model-pins.mjs`).

## Word-boundary models (sub-project 8C Task 24) — in the repository, in the bundled speech package
status: used (8C Task 24): the analyzer applies the start model to every word start; the end model ships as a Task 25 candidate only.
`data/boundary-start-v1.bin` and `data/boundary-end-v1.bin` in `resources/plugins/bundled/speech/`
are Finisher's own gradient-boosted tree models (MIT, this repository's `LICENSE`), trained by the
project. Training data, all permissively licensed: LibriSpeech train-clean-100 and
train-clean-360 (OpenSLR 12, CC BY 4.0, by Vassil Panayotov, Guoguo Chen, Daniel Povey and
Sanjeev Khudanpur), Multilingual LibriSpeech train de/es/fr/pt (OpenSLR 94, CC BY 4.0, Pratap
et al.) and 327 MUSAN music files (OpenSLR 17, CC BY 4.0, by David Snyder, Guoguo Chen and Daniel
Povey; each file public domain or CC BY under its own LICENSE entry). The reference timings came
from Montreal Forced Aligner (MIT) runs with acoustic models the project trained. No third-party
file is included in either model. The data cards `cards/boundary-start.md` and
`cards/boundary-end.md` list every corpus archive, the music files with their licences and
sources, the training tools and the validation results; `models.lock.json` pins both files by
SHA-256 (`source: trained`).

## LanceDB (Apache-2.0)
status: planned

## dav1d (BSD-2-Clause) — `fin-dav1d-sys` (AV1 decode)
status: used (sub-projects 6A and 6B-1: looks, proxies, thumbnails, the deep probe, AV1 in MP4 and
WebM), built from source: the git submodule `third_party/dav1d` at
tag 1.5.4 (commit 54706fc6bc0cdecab7e9593974a4039cc038fca7), the decoder library only (8- and
16-bit, no tools), linked statically through `fin-dav1d-sys` (whose `csrc/dav1d_shim.c` is
Finisher's own, MIT). AV1 itself is under the Alliance for Open Media Patent License 1.0 (the
SVT-AV1 section below has it in full). The compiled sources carry the licences below, in full;
`third_party/native.json` pins each text by BLAKE3.

### dav1d: BSD-2-Clause (`COPYING`)
The library's licence. Individual files add copyright lines under the same text: Two Orioles,
LLC; Martin Storsjo; Janne Grunau; VideoLabs; Niklas Haas; Matthias Dressel; Arm Limited;
The rav1e contributors; Nathan Egge.
```text
Copyright © 2018-2025, VideoLAN and dav1d authors
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### dav1d: ISC for x264's `x86inc.asm` (`src/ext/x86/x86inc.asm`, x86_64 builds)
```text
Copyright (C) 2005-2024 x264 project

Authors: Loren Merritt <lorenm@u.washington.edu>
         Henrik Gramner <henrik@gramner.com>
         Anton Mitrofanov <BugMaster@narod.ru>
         Fiona Glaser <fiona@x264.com>

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

## libopus (BSD-3-Clause) — `fin-opus-sys` (Opus decode and encode)
status: used (sub-project 6C), built from source: the git submodule `third_party/opus` at tag
v1.6.1 (commit 22244de5a79bd1d6d623c32e72bf1954b56235be), the codec library only (float, no
DNN, DRED, OSCE, intrinsics or assembly), linked statically through `fin-opus-sys` (whose
`shim/fin_opus_shim.c` is Finisher's own, MIT). Opus is subject to the royalty-free patent
licences of Xiph.Org, Microsoft and Broadcom that `COPYING` names (RFC 6716's IETF IPR
declarations). `third_party/native.json` pins the text by BLAKE3.

### libopus: BSD-3-Clause (`COPYING`)
```text
Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/
```

## vo-aacenc (Apache-2.0) — `fin-aacenc-sys` (AAC-LC encode, Linux only)
status: used (sub-project 6C, Task 14), built from source **for Linux targets only**: the git
submodule `third_party/vo-aacenc` (Finisher's fork, spec §6.4) at upstream commit
a277487e051e92e99a532294eed3c673f4d879f2 (release 0.1.3, after the v0.1.3 tag), the encoder
library only (fixed point, C paths, no ARM assembly), linked statically through
`fin-aacenc-sys` (whose `shim/fin_aacenc_shim.c` is Finisher's own, MIT). macOS and Windows
builds contain none of it. Apache-2.0's patent grant covers VisualOn's contributions only; the
AAC patent pool is counsel item 6.1 (`aacenc/patent_disclaimer.txt`: "THIS IS NOT A GRANT OF
PATENT RIGHTS"). `third_party/native.json` pins `COPYING` and `NOTICE` by BLAKE3.

### vo-aacenc: the NOTICE (Apache-2.0 §4(d); the rest of the file is the licence below)
```text
   =========================================================================
   ==  NOTICE file corresponding to the section 4 d of                    ==
   ==  the Apache License, Version 2.0,                                   ==
   ==  in this case for Additional Codecs code.                           ==
   =========================================================================

Additional Codecs
These files are Copyright 2003-2010 VisualOn, but released under
the Apache2 License.
```

### vo-aacenc: Apache License 2.0 (`COPYING`)
```text
Apache License
Version 2.0, January 2004
http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

"License" shall mean the terms and conditions for use, reproduction, and
distribution as defined by Sections 1 through 9 of this document.

"Licensor" shall mean the copyright owner or entity authorized by the
copyright owner that is granting the License.

"Legal Entity" shall mean the union of the acting entity and all other
entities that control, are controlled by, or are under common control with
that entity. For the purposes of this definition, "control" means (i) the
power, direct or indirect, to cause the direction or management of such
entity, whether by contract or otherwise, or (ii) ownership of fifty
percent (50%) or more of the outstanding shares, or (iii) beneficial
ownership of such entity.

"You" (or "Your") shall mean an individual or Legal Entity exercising
permissions granted by this License.

"Source" form shall mean the preferred form for making modifications,
including but not limited to software source code, documentation source,
and configuration files.

"Object" form shall mean any form resulting from mechanical transformation
or translation of a Source form, including but not limited to compiled
object code, generated documentation, and conversions to other media types.

"Work" shall mean the work of authorship, whether in Source or Object form,
made available under the License, as indicated by a copyright notice that
is included in or attached to the work (an example is provided in the
Appendix below).

"Derivative Works" shall mean any work, whether in Source or Object form,
that is based on (or derived from) the Work and for which the editorial
revisions, annotations, elaborations, or other modifications represent, as
a whole, an original work of authorship. For the purposes of this License,
Derivative Works shall not include works that remain separable from, or
merely link (or bind by name) to the interfaces of, the Work and Derivative
Works thereof.

"Contribution" shall mean any work of authorship, including the original
version of the Work and any modifications or additions to that Work or
Derivative Works thereof, that is intentionally submitted to Licensor for
inclusion in the Work by the copyright owner or by an individual or Legal
Entity authorized to submit on behalf of the copyright owner. For the
purposes of this definition, "submitted" means any form of electronic,
verbal, or written communication sent to the Licensor or its
representatives, including but not limited to communication on electronic
mailing lists, source code control systems, and issue tracking systems that
are managed by, or on behalf of, the Licensor for the purpose of discussing
and improving the Work, but excluding communication that is conspicuously
marked or otherwise designated in writing by the copyright owner as "Not a
Contribution."

"Contributor" shall mean Licensor and any individual or Legal Entity on
behalf of whom a Contribution has been received by Licensor and
subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of this
License, each Contributor hereby grants to You a perpetual, worldwide,
non-exclusive, no-charge, royalty-free, irrevocable copyright license to
reproduce, prepare Derivative Works of, publicly display, publicly perform,
sublicense, and distribute the Work and such Derivative Works in Source or
Object form.

3. Grant of Patent License. Subject to the terms and conditions of this
License, each Contributor hereby grants to You a perpetual, worldwide,
non-exclusive, no-charge, royalty-free, irrevocable (except as stated in
this section) patent license to make, have made, use, offer to sell, sell,
import, and otherwise transfer the Work, where such license applies only to
those patent claims licensable by such Contributor that are necessarily
infringed by their Contribution(s) alone or by combination of their
Contribution(s) with the Work to which such Contribution(s) was submitted.
If You institute patent litigation against any entity (including a
cross-claim or counterclaim in a lawsuit) alleging that the Work or a
Contribution incorporated within the Work constitutes direct or
contributory patent infringement, then any patent licenses granted to You
under this License for that Work shall terminate as of the date such
litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the Work or
Derivative Works thereof in any medium, with or without modifications, and
in Source or Object form, provided that You meet the following conditions:

   1. You must give any other recipients of the Work or Derivative Works a
copy of this License; and

   2. You must cause any modified files to carry prominent notices stating
that You changed the files; and

   3. You must retain, in the Source form of any Derivative Works that You
distribute, all copyright, patent, trademark, and attribution notices from
the Source form of the Work, excluding those notices that do not pertain to
any part of the Derivative Works; and

   4. If the Work includes a "NOTICE" text file as part of its
distribution, then any Derivative Works that You distribute must include a
readable copy of the attribution notices contained within such NOTICE file,
excluding those notices that do not pertain to any part of the Derivative
Works, in at least one of the following places: within a NOTICE text file
distributed as part of the Derivative Works; within the Source form or
documentation, if provided along with the Derivative Works; or, within a
display generated by the Derivative Works, if and wherever such third-party
notices normally appear. The contents of the NOTICE file are for
informational purposes only and do not modify the License. You may add Your
own attribution notices within Derivative Works that You distribute,
alongside or as an addendum to the NOTICE text from the Work, provided that
such additional attribution notices cannot be construed as modifying the
License.

You may add Your own copyright statement to Your modifications and may
provide additional or different license terms and conditions for use,
reproduction, or distribution of Your modifications, or for any such
Derivative Works as a whole, provided Your use, reproduction, and
distribution of the Work otherwise complies with the conditions stated in
this License.

5. Submission of Contributions. Unless You explicitly state otherwise, any
Contribution intentionally submitted for inclusion in the Work by You to
the Licensor shall be under the terms and conditions of this License,
without any additional terms or conditions. Notwithstanding the above,
nothing herein shall supersede or modify the terms of any separate license
agreement you may have executed with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
names, trademarks, service marks, or product names of the Licensor, except
as required for reasonable and customary use in describing the origin of
the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or agreed to
in writing, Licensor provides the Work (and each Contributor provides its
Contributions) on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
KIND, either express or implied, including, without limitation, any
warranties or conditions of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or
FITNESS FOR A PARTICULAR PURPOSE. You are solely responsible for
determining the appropriateness of using or redistributing the Work and
assume any risks associated with Your exercise of permissions under this
License.

8. Limitation of Liability. In no event and under no legal theory, whether
in tort (including negligence), contract, or otherwise, unless required by
applicable law (such as deliberate and grossly negligent acts) or agreed to
in writing, shall any Contributor be liable to You for damages, including
any direct, indirect, special, incidental, or consequential damages of any
character arising as a result of this License or out of the use or
inability to use the Work (including but not limited to damages for loss of
goodwill, work stoppage, computer failure or malfunction, or any and all
other commercial damages or losses), even if such Contributor has been
advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing the
Work or Derivative Works thereof, You may choose to offer, and charge a fee
for, acceptance of support, warranty, indemnity, or other liability
obligations and/or rights consistent with this License. However, in
accepting such obligations, You may act only on Your own behalf and on Your
sole responsibility, not on behalf of any other Contributor, and only if
You agree to indemnify, defend, and hold each Contributor harmless for any
liability incurred by, or claims asserted against, such Contributor by
reason of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work

To apply the Apache License to your work, attach the following boilerplate
notice, with the fields enclosed by brackets "[]" replaced with your own
identifying information. (Don't include the brackets!) The text should be
enclosed in the appropriate comment syntax for the file format. We also
recommend that a file or class name and description of purpose be included
on the same "printed page" as the copyright notice for easier
identification within third-party archives.

 Copyright [yyyy] [name of copyright owner]

 Licensed under the Apache License, Version 2.0 (the "License"); you may
 not use this file except in compliance with the License. You may obtain a
 copy of the License at

 http://www.apache.org/licenses/LICENSE-2.0

 Unless required by applicable
 law or agreed to in writing, software distributed under the License is
 distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
 KIND, either express or implied. See the License for the specific language
 governing permissions and limitations under the License.
```

## SVT-AV1 (BSD-3-Clause-Clear) — `fin-svt-sys` (AV1 encode)
status: used (sub-projects 6A and 6B-1: test fixtures, and the encoder of every 6B-1 proxy), built from source: the git submodule `third_party/svt-av1` at
tag v4.3.0 (commit e3d63405f9ba8219913a7276c2c47d10e5d022fe), the encoder library only, linked
statically through `fin-svt-sys` (whose `csrc/svt_shim.c` is Finisher's own, MIT). The
compiled sources carry the licences below, in full; `third_party/native.json` pins each text by
BLAKE3.

### SVT-AV1: the Clear BSD License (`LICENSE.md`)
```text
BSD 3-Clause Clear License
The Clear BSD License

Copyright (c) 2021, Alliance for Open Media

All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted (subject to the limitations in the disclaimer below)
provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the distribution.

3. Neither the name of the Alliance for Open Media nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

NO EXPRESS OR IMPLIED LICENSES TO ANY PARTY'S PATENT RIGHTS ARE GRANTED BY THIS LICENSE.
THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY
EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL
THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT
OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### SVT-AV1: Alliance for Open Media Patent License 1.0 (`PATENTS.md`)
The BSD-3-Clause-Clear text grants no patent rights; the AV1 patent licence is this one.

```text
**Alliance for Open Media Patent License 1.0**

 1. **License Terms.**

    **Patent License.** Subject to the terms and conditions of this License, each
     Licensor, on behalf of itself and successors in interest and assigns,
     grants Licensee a non-sublicensable, perpetual, worldwide, non-exclusive,
     no-charge, royalty-free, irrevocable (except as expressly stated in this
     License) patent license to its Necessary Claims to make, use, sell, offer
     for sale, import or distribute any Implementation.

     **Conditions.**

    *Availability.* As a condition to the grant of rights to Licensee to make,
       sell, offer for sale, import or distribute an Implementation under
       Section 1.1, Licensee must make its Necessary Claims available under
       this License, and must reproduce this License with any Implementation
       as follows:

          a. For distribution in source code, by including this License in the
          root directory of the source code with its Implementation.

          b. For distribution in any other form (including binary, object form,
          and/or hardware description code (e.g., HDL, RTL, Gate Level Netlist,
          GDSII, etc.)), by including this License in the documentation, legal
          notices, and/or other written materials provided with the
          Implementation.

    *Additional Conditions.* This license is directly from Licensor to
       Licensee.  Licensee acknowledges as a condition of benefiting from it
       that no rights from Licensor are received from suppliers, distributors,
       or otherwise in connection with this License.

    **Defensive Termination**. If any Licensee, its Affiliates, or its agents
     initiates patent litigation or files, maintains, or voluntarily
     participates in a lawsuit against another entity or any person asserting
     that any Implementation infringes Necessary Claims, any patent licenses
     granted under this License directly to the Licensee are immediately
     terminated as of the date of the initiation of action unless 1) that suit
     was in response to a corresponding suit regarding an Implementation first
     brought against an initiating entity, or 2) that suit was brought to
     enforce the terms of this License (including intervention in a third-party
     action by a Licensee).

    **Disclaimers.** The Reference Implementation and Specification are provided
     "AS IS" and without warranty. The entire risk as to implementing or
     otherwise using the Reference Implementation or Specification is assumed
     by the implementer and user. Licensor expressly disclaims any warranties
     (express, implied, or otherwise), including implied warranties of
     merchantability, non-infringement, fitness for a particular purpose, or
     title, related to the material. IN NO EVENT WILL LICENSOR BE LIABLE TO
     ANY OTHER PARTY FOR LOST PROFITS OR ANY FORM OF INDIRECT, SPECIAL,
     INCIDENTAL, OR CONSEQUENTIAL DAMAGES OF ANY CHARACTER FROM ANY CAUSES OF
     ACTION OF ANY KIND WITH RESPECT TO THIS LICENSE, WHETHER BASED ON BREACH
     OF CONTRACT, TORT (INCLUDING NEGLIGENCE), OR OTHERWISE, AND WHETHER OR
     NOT THE OTHER PARTRY HAS BEEN ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

2. **Definitions.**

     **Affiliate.**  "Affiliate" means an entity that directly or indirectly
     Controls, is Controlled by, or is under common Control of that party.

    **Control.** "Control" means direct or indirect control of more than 50% of
     the voting power to elect directors of that corporation, or for any other
     entity, the power to direct management of such entity.

    **Decoder.**  "Decoder" means any decoder that conforms fully with all
     non-optional portions of the Specification.

    **Encoder.**  "Encoder" means any encoder that produces a bitstream that can
     be decoded by a Decoder only to the extent it produces such a bitstream.

    **Final Deliverable.**  "Final Deliverable" means the final version of a
     deliverable approved by the Alliance for Open Media as a Final
     Deliverable.

    **Implementation.**  "Implementation" means any implementation, including the
     Reference Implementation, that is an Encoder and/or a Decoder. An
     Implementation also includes components of an Implementation only to the
     extent they are used as part of an Implementation.

    **License.** "License" means this license.

    **Licensee.** "Licensee" means any person or entity who exercises patent
     rights granted under this License.

    **Licensor.**  "Licensor" means (i) any Licensee that makes, sells, offers
     for sale, imports or distributes any Implementation, or (ii) a person
     or entity that has a licensing obligation to the Implementation as a
     result of its membership and/or participation in the Alliance for Open
     Media working group that developed the Specification.

    **Necessary Claims.**  "Necessary Claims" means all claims of patents or
      patent applications, (a) that currently or at any time in the future,
      are owned or controlled by the Licensor, and (b) (i) would be an
      Essential Claim as defined by the W3C Policy as of February 5, 2004
      (https://www.w3.org/Consortium/Patent-Policy-20040205/#def-essential)
      as if the Specification was a W3C Recommendation; or (ii) are infringed
      by the Reference Implementation.

     **Reference Implementation.** "Reference Implementation" means an Encoder
      and/or Decoder released by the Alliance for Open Media as a Final
      Deliverable.

     **Specification.** "Specification" means the specification designated by
      the Alliance for Open Media as a Final Deliverable for which this
      License was issued.
```

### SVT-AV1: BSD-2-Clause for the files derived from libaom (`LICENSE-BSD2.md`)
```text
Copyright (c) 2019, Alliance for Open Media. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the
   distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS
FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE
COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN
ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```

### SVT-AV1: BSD-2-Clause for the assembly derived from dav1d (`Source/Lib/ASM_NEON/dav1d_*.S`, `Source/Lib/ASM_AVX2/*`)
The text as `Source/Lib/ASM_NEON/dav1d_asm.S` carries it; the other files' copyright lines
read "Copyright © 2018–2023, VideoLAN and dav1d authors", some adding "Two Orioles, LLC",
"Janne Grunau" or "Martin Storsjo", under the same terms.

```text
Copyright © 2018, VideoLAN and dav1d authors
Copyright © 2018, Janne Grunau
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### SVT-AV1: ISC for x264's `x86inc.asm` (`Source/Lib/ASM_SSE2/x86inc.asm`, `Source/Lib/ASM_AVX2/dav1d_x86inc.asm`)
```text
Copyright (C) 2005-2016 x264 project

Authors: Loren Merritt <lorenm@u.washington.edu>
         Anton Mitrofanov <BugMaster@narod.ru>
         Fiona Glaser <fiona@x264.com>
         Henrik Gramner <henrik@gramner.com>

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

### SVT-AV1: MIT for `Source/Lib/Codec/vector.c` and `vector.h`
```text
The MIT License(MIT)
Copyright(c) 2016 Peter Goldsborough

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files(the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions :

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

### SVT-AV1: BSD-3-Clause for FAST corner detection (`third_party/fastfeat/LICENSE`)
```text
Copyright (c) 2006, 2008 Edward Rosten
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:


	*Redistributions of source code must retain the above copyright
	 notice, this list of conditions and the following disclaimer.

	*Redistributions in binary form must reproduce the above copyright
	 notice, this list of conditions and the following disclaimer in the
	 documentation and/or other materials provided with the distribution.

	*Neither the name of the University of Cambridge nor the names of 
	 its contributors may be used to endorse or promote products derived 
	 from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE COPYRIGHT OWNER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### SVT-AV1: MIT for safestringlib (`third_party/safestringlib/LICENSE`)
```text
MIT License

Copyright (c) 2014-2018 Intel Corporation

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

================================================================================

Copyright (C) 2012, 2013 Cisco Systems
All rights reserved.

Permission is hereby granted, free of charge, to any person
obtaining a copy of this software and associated documentation
files (the "Software"), to deal in the Software without
restriction, including without limitation the rights to use,
copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES
OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT.  IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
OTHER DEALINGS IN THE SOFTWARE.
```

## wgpu-hal (MIT OR Apache-2.0) — `wgpu-hal`, `fin-compositor` (patched copy)
status: used (7C Task 21, #876). **Patched copy.** Finisher vendors `wgpu-hal` 30.0.1 (crates.io;
upstream `https://github.com/gfx-rs/wgpu`, commit `40f4a34e`) in `third_party/wgpu-hal/` and
patches it in with `[patch.crates-io]`, adding a Metal shader archive
(`third_party/wgpu-hal/UPSTREAM.md` and `PATCHES.md`). Its licence is the wgpu crates' MIT OR
Apache-2.0 listed below; `LICENSE.MIT` and `LICENSE.APACHE` are kept in the copy.

## cros-codecs (BSD-3-Clause) — `cros-codecs`, `fin-codecs` (VP9 and AV1 bitstream parsers)
status: used (sub-project 6B-2, Task 2). **Trimmed copy: VP9 and AV1 parsers only.** Finisher
vendors `cros-codecs` 0.0.6 (crates.io; upstream `https://github.com/chromeos/cros-codecs`, commit
`7a4211c5`) in `third_party/cros-codecs/` and patches it in with `[patch.crates-io]`: the VP9 and
AV1 bitstream parsers and the bit readers they use, with the H.264, HEVC and VP8 modules, the
decoders, the VA-API and V4L2 backends, the encoders, the tests and every Cargo feature deleted
(OD1, OD10; `third_party/cros-codecs/UPSTREAM.md` and `PATCHES.md` say what and why, and
`scripts/check-cros-codecs-trim.mjs` keeps it so). Its `LICENSE` and `Cargo.toml` `license`
field, read 2026-11-18 before vendoring, are BSD-3-Clause. Each kept file keeps its
own "Copyright 2022", "2023" or "2024 The ChromiumOS Authors" header (Copyright 2022–2024 The
ChromiumOS Authors; the `LICENSE` text says 2022). Finisher's own VP9 and AV1 state machines
(`fin-codecs::stateless`) are written against these parsers and, where ported from upstream's
decoders, name them in their file headers.

```
Copyright 2022 The ChromiumOS Authors

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software without
   specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## libvpx (BSD-3-Clause) — `fin-vpx-sys` (VP9 decode, Linux x86_64 and aarch64 only)
status: used (sub-batch 6B-2 Task 9: VP9 decode on Linux x86_64 and, since #376, Linux aarch64;
moved out of 6B-1 by its plan's Decision 16; no libvpx on Windows or macOS, 6B-2 OD11), built
from source: the git
submodule `third_party/libvpx` at tag v1.17.0 (2026-08-21, commit 6df3ec34557879fff673706f4a1d9fbd0f3a6f0e),
the VP9 decoder library only (high bit depth; no encoder, no VP8, no post-processing, no tools),
linked statically through `fin-vpx-sys` (whose `shim/fin_vpx.c` is Finisher's own, MIT) from the
configuration `scripts/gen-vpx-config.mjs` generates with libvpx's own `configure` (committed
under `crates/fin-vpx-sys/config/`). VP9 is under Google's royalty-free patent grant below
(`PATENTS`; third-party pool claims are on counsel's list, 6B-2 OD12). The test vectors under
`crates/fin-codecs/tests/data/vp9/` are the project's own, same licence. The compiled sources
carry the licences below, in full; `third_party/native.json` pins each text by BLAKE3.

### libvpx: BSD-3-Clause (`LICENSE`)
The library's licence (The WebM Project authors; `vpx_util/vpx_thread.c` is Google Inc.'s, under
the same text).
```text
Copyright (c) 2010, The WebM Project authors. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.

  * Neither the name of Google, nor the WebM Project, nor the names
    of its contributors may be used to endorse or promote products
    derived from this software without specific prior written
    permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### libvpx: the patent grant (`PATENTS`)
```text
Additional IP Rights Grant (Patents)
------------------------------------

"These implementations" means the copyrightable works that implement the WebM
codecs distributed by Google as part of the WebM Project.

Google hereby grants to you a perpetual, worldwide, non-exclusive, no-charge,
royalty-free, irrevocable (except as stated in this section) patent license to
make, have made, use, offer to sell, sell, import, transfer, and otherwise
run, modify and propagate the contents of these implementations of WebM, where
such license applies only to those patent claims, both currently owned by
Google and acquired in the future, licensable by Google that are necessarily
infringed by these implementations of WebM. This grant does not include claims
that would be infringed only as a consequence of further modification of these
implementations. If you or your agent or exclusive licensee institute or order
or agree to the institution of patent litigation or any other patent
enforcement activity against any entity (including a cross-claim or
counterclaim in a lawsuit) alleging that any of these implementations of WebM
or any code incorporated within any of these implementations of WebM
constitute direct or contributory patent infringement, or inducement of
patent infringement, then any patent rights granted to you under this License
for these implementations of WebM shall terminate as of the date such
litigation is filed.
```

### libvpx: ISC for x264's `x86inc.asm` (`third_party/x86inc/x86inc.asm`, x86_64 builds)
```text
Copyright (C) 2005-2012 x264 project

Authors: Loren Merritt <lorenm@u.washington.edu>
         Anton Mitrofanov <BugMaster@narod.ru>
         Jason Garrett-Glaser <darkshikari@gmail.com>
         Henrik Gramner <hengar-6@student.ltu.se>

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

### libvpx: the notice in `x86inc.asm`'s own header (`third_party/x86inc/x86inc.asm`, as shipped)
The assembly carries its own copyright notice, newer than the standalone `LICENSE` above; both
are retained.
```text
Copyright (C) 2005-2019 x264 project

Authors: Loren Merritt <lorenm@u.washington.edu>
         Henrik Gramner <henrik@gramner.com>
         Anton Mitrofanov <BugMaster@narod.ru>
         Fiona Glaser <fiona@x264.com>

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

## OpenTimelineIO (Apache-2.0) — file format
status: planned

## Codex (Apache-2.0) — bundled agent CLI
status: planned

## OpenAI Codex CLI 0.167.0 (Apache-2.0) — the pinned `codex` and `rg` executables (sub-project 7E)
status: used in development and CI only (sub-project 7E, Task 2; #874: Finisher runs the user's
own Codex, and no install, build or package fetches or ships this one), **unmodified, as separate
executables** started as child processes (`finisherd` never links them): `codex`
(`bin/codex[.exe]`) and the `rg` (ripgrep, Unlicense OR MIT) beside it (`codex-path/rg[.exe]`),
from the npm platform packages `@openai/codex@0.167.0-<target>` pinned by sha512 in
`vendor/codex/pin.json` and fetched by `pnpm codex:pin`, a dev/CI tool (never committed), to
regenerate and check the schema snapshot and run the real-binary tests. **Never fetched:** the package's
`codex-resources/bwrap` (LGPL-2.0-or-later, spec §17) and its code-mode host;
`scripts/check-codex-pin.mjs` refuses either in the pin. `vendor/codex/0.167.0/` also holds the
generated app-server JSON schema and the feature list of that binary (Apache-2.0 data), with
`LICENSE` (the Apache License 2.0) and `NOTICE` taken from the `rust-v0.167.0` tag of
github.com/openai/codex (the npm packages carry neither).
**Interface for** (sub-project 7E, Task 9S; plan AM-17): Codex's known-safe rule for commands in
manual mode, read from `codex-rs/core/src/exec_policy.rs` and its tests (`exec_policy_tests.rs`) at the
`rust-v0.167.0` tag, into `apps/finisherd/src/agent/codex/known-safe.ts` with a test table from
the same tests. 0.167.0 has no built-in list (a command no exec-policy rule matches prompts under
`untrusted`), so `known-safe.ts` holds no list and only its fail-closed rule: no code is taken
from the source, which is read under the Apache License 2.0 and the NOTICE below.

### OpenAI Codex: the NOTICE (Apache-2.0 §4(d); the licence is `vendor/codex/0.167.0/LICENSE`)
```text
OpenAI Codex
Copyright 2025 OpenAI

This project includes code derived from [Ratatui](https://github.com/ratatui/ratatui), licensed under the MIT license.
Copyright (c) 2016-2022 Florian Dehau
Copyright (c) 2023-2025 The Ratatui Developers
```

## cosmic-text (MIT OR Apache-2.0) and its shaping stack — `fin-text`
status: used (sub-project 4C), as Cargo dependencies; no code is copied.
- `cosmic-text` 0.19 (MIT OR Apache-2.0), built `no_std` without `swash`;
- `harfrust` 0.5 (MIT), `fontdb` 0.23 (MIT), `skrifa` 0.40 and `read-fonts` (MIT OR Apache-2.0),
  `ttf-parser` (MIT OR Apache-2.0);
- `unicode-bidi`, `unicode-script`, `unicode-segmentation` (MIT OR Apache-2.0),
  `unicode-linebreak` (Apache-2.0), `libm` and `core_maths` (MIT);
- **`self_cell`** 1.x is offered under Apache-2.0 OR GPL-2.0-only. **Finisher uses it under
  Apache-2.0 only.**

Fonts are never bundled; test fonts are generated at test time by the dev-only
`fin-testfonts` crate (`write-fonts`, MIT OR Apache-2.0).

## ureq, rustls and ring — `fin-fonts` (HTTP and TLS for font fetching)
status: used (sub-project 4C), as Cargo dependencies; no code is copied.
- `ureq` 3.5 (MIT OR Apache-2.0), `ureq-proto`, `http`, `httparse` (MIT OR Apache-2.0);
- `rustls` 0.23 (Apache-2.0 OR ISC OR MIT) with the **`ring`** 0.17 provider (Apache-2.0 AND
  ISC; both terms apply), `rustls-webpki` (ISC), `untrusted` (ISC), `rustls-pki-types`
  (MIT OR Apache-2.0), `subtle` (BSD-3-Clause);
- `rustls-platform-verifier` 0.7 (MIT OR Apache-2.0) over the OS trust store:
  `rustls-native-certs` (Apache-2.0 OR ISC OR MIT) on Linux, `security-framework`
  (MIT OR Apache-2.0) on macOS; `winreg` (MIT) for the Windows system proxy;
- `sha2` (MIT OR Apache-2.0), `zip` 9 (MIT) with `flate2` (MIT OR Apache-2.0) and `zlib-rs`
  (Zlib).

Not used: `webpki-roots`/`webpki-root-certs` (CDLA-Permissive-2.0; only wasm32 and Android
would pull them, which `deny.toml` `[graph] targets` leaves out). `aws-lc-rs` is used since
sub-project 8A (`fin-registry`, below).

## imagesize — `fin-probe` (image sizes)
status: used (sub-project 4C), as Cargo dependencies; no code is copied.
- `imagesize` 0.15 (MIT): PNG, JPEG and WebP sizes from the header (an SVG's size is
  `media.svgCheck`'s: its `roxmltree` is listed under resvg above).

dotLottie archives use the `zip` and `flate2` stack listed under `fin-fonts`.

## png and fdeflate — `fin-workers` (the `media.look` PNG writer)
status: used (sub-project 6A, Task 11), as Cargo dependencies; no code is copied.
- `png` 0.18 (MIT OR Apache-2.0): encodes and decodes PNG; `media.look` writes its frames with it;
- `fdeflate` 0.3 (MIT OR Apache-2.0): `png`'s fast deflate; the rest of its stack (`flate2`,
  `crc32fast`, `miniz_oxide`) is listed under `fin-fonts` and "Other Cargo dependencies".

## zune-jpeg, image-webp and kamadak-exif — `fin-graphics` (image layers)
status: used (sub-project 6D, Task 13), as Cargo dependencies; no code is copied. `png` (above)
also decodes PNG image layers.
- `zune-jpeg` 0.5.15 and `zune-core` 0.5.3 (MIT OR Apache-2.0 OR Zlib): JPEG decoding, baseline
  and progressive, with its default features (its `x86`/`neon` SIMD IDCT);
- `image-webp` 0.2.4 (MIT OR Apache-2.0): WebP decoding (lossy, lossless, alpha), with
  `byteorder-lite` 0.1.0 (Unlicense OR MIT) and `quick-error` 2.0.1 (MIT/Apache-2.0);
- `kamadak-exif` 0.6.2 (BSD-2-Clause, Copyright (c) 2016-2023 KAMADA Ken'ichi) and its
  `mutate_once` 0.1.2 (BSD-2-Clause, Copyright (c) 2019 KAMADA Ken'ichi): the EXIF orientation
  tag. Both under these terms:

```text
Copyright (c) 2016-2023 KAMADA Ken'ichi.
Copyright (c) 2019 KAMADA Ken'ichi.
All rights reserved.


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS'' AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
```

## swash and zeno — `fin-captions` (the caption raster)
status: used (sub-project 6D, Task 19), as Cargo dependencies; no code is copied.
- `swash` 0.2.10 (Apache-2.0 OR MIT): glyph outlines through its scaler, unhinted, built
  without `std` (features `scale`, `render`, `libm`), over `skrifa` 0.40 (above);
- `zeno` 0.3.3 (Apache-2.0 OR MIT): path rasterising and stroking, without `std` (its
  transcendentals are `libm`'s);
- `yazi` 0.2.1 (Apache-2.0 OR MIT): swash's inflate, for PNG bitmap glyphs.

## ebur128 — `fin-audio` (BS.1770 loudness measurement)
status: used (sub-project 6C, Task 10), as Cargo dependencies; no code is copied.
- `ebur128` 0.1.11 (MIT): integrated loudness, loudness range, sample and true peak, built with
  default features only (no C reference tests);
- `dasp_frame` and `dasp_sample` 0.11.0 (MIT OR Apache-2.0): `ebur128`'s sample and frame types.

## symphonia — `fin-codecs` and `fin-probe` (audio containers and decoders, MPL-2.0)
status: used (sub-project 6C, Tasks 12 and 17), as Cargo dependencies, unmodified; no code is
copied. `fin-probe` (and so `fin-node`, which probes in-process) takes the features `aiff`, `caf`,
`flac`, `ogg` and `mp3` for their format readers only (6C Decision 14; no decoder is opened there).
`symphonia` 0.6.1 is built with `default-features = false` and the features `wav`, `aiff`,
`flac`, `ogg`, `vorbis`, `mp3`, `alac`, `caf` and `pcm` (never `opt-simd*`, so `rustfft` is not
in the tree), plus `aac` (symphonia's AAC-LC decoder, `symphonia-codec-aac`) **on Linux targets
only** (6C Task 14; macOS and Windows decode AAC with the OS codec); its MPL-2.0 crates and their source are listed under "MPL-2.0 §3.2" below. Its
other dependencies that ship:
- `extended` 0.1.0 (MIT): 80-bit extended floats (AIFF's sample rate), for `symphonia-format-riff`;
- `regex-lite` 0.1.9 (MIT OR Apache-2.0): tag parsing in `symphonia-metadata`;
- `lazy_static` 1.5.1 (MIT OR Apache-2.0): symphonia's default codec and format registries.

## keyring, secret-service and zbus — `fin-node` (the vault's OS keychain)
status: used (sub-project 5B, Task 2), as Cargo dependencies; no code is copied.
- `keyring` **=3.6.3** (MIT OR Apache-2.0), `default-features = false` with `apple-native`,
  `windows-native`, `async-secret-service`, `async-io`, `crypto-rust`: the macOS Keychain
  through `security-framework` 3 (MIT OR Apache-2.0), Windows Credential Manager through
  `windows-sys` (MIT OR Apache-2.0), the Linux Secret Service through `secret-service` 4.0.0
  (MIT OR Apache-2.0) over the pure-Rust D-Bus `zbus` 4.4.0, `zbus_names`, `zvariant` (MIT),
  with `aes`, `cbc`, `hkdf`, `sha2` (MIT OR Apache-2.0) and the `async-io` executor stack
  (`async-io`, `async-executor`, `async-channel`, `async-broadcast`, `event-listener`,
  `futures-lite`, `polling`: Apache-2.0 OR MIT);
- `secret-service` is also a direct dependency on Linux, only to ask whether the default
  collection is locked before `keyring` reads it (so a locked keychain never prompts);
- **not used:** `keyring`'s `sync-secret-service`/`linux-native` backends: `dbus` and
  `libdbus-sys` (libdbus is AFL-2.1 OR GPL-2.0+) appear in `Cargo.lock` as unselected optional
  dependencies and are never built (`crates/fin-node/tests/vault.rs` `no_dbus_feature`);
- `ring` 0.17 (the identity key, the wrapped file store) and `base64` 0.22 (MIT OR Apache-2.0)
  were already in the tree.
- the rest of that graph, new with it (each crate's licence text is its own `LICENSE-*` file
  in its package on crates.io):
  - MIT OR Apache-2.0: `block-padding` 0.3.3, `cipher` 0.4.4, `crossbeam-utils` 0.8.23, `enumflags2_derive` 0.7.12, `enumflags2` 0.7.12, `inout` 0.1.4, `ordered-stream` 0.2.0, `piper` 0.2.5, `proc-macro-crate` 3.5.0, `serde_repr` 0.1.21, `sha1` 0.10.7, `toml_datetime` 1.1.2+spec-1.1.0, `toml_edit` 0.25.17+spec-1.1.0, `toml_parser` 1.1.5+spec-1.1.0, `windows_x86_64_msvc` 0.53.1;
  - Apache-2.0 OR MIT: `async-fs` 2.2.0, `async-lock` 3.4.2, `async-task` 4.7.1, `atomic-waker` 1.1.2, `blocking` 1.7.0, `concurrent-queue` 2.5.0, `event-listener-strategy` 0.5.4, `parking` 2.2.1, `zeroize_derive` 1.5.0;
  - MIT: `endi` 1.1.1, `generic-array` 0.14.7, `memoffset` 0.9.1, `winnow` 1.0.4, `xdg-home` 1.3.0, `zbus_macros` 4.4.0, `zvariant_derive` 4.2.0, `zvariant_utils` 2.1.0;
  - Unlicense OR MIT: `byteorder` 1.5.0;

## rcgen and qrcode — `fin-node` (remote-listener certificates and pairing QR codes)
status: used (sub-project 5B, Task 3), as Cargo dependencies; no code is copied.
- `rcgen` 0.14.10 (MIT OR Apache-2.0), `default-features = false` with `ring` and `pem`:
  self-signed certificates from the identity key; with it `yasna` 0.6.0, `time` 0.3.55,
  `time-core` 0.1.9, `time-macros` 0.2.32, `deranged` 0.5.9, `num-conv` 0.2.2, `powerfmt`
  0.2.1 (all MIT OR Apache-2.0); `pem` is listed below;
- `qrcode` 0.14.1 (MIT OR Apache-2.0), `default-features = false` with `svg` only (its Unicode
  renderer needs no feature): the pairing link as SVG and as text;
- tests only (never shipped): `rqrr` 0.11 ((MIT OR Apache-2.0) AND ISC) decodes the QR code
  back, with `g2p`, `g2gen`, `g2poly`, `lru` and `hashbrown` (MIT or MIT OR Apache-2.0);
- **not used:** `rcgen`'s `x509-parser` feature: `x509-parser`, `asn1-rs`, `der-parser`, `nom`
  and `oid-registry` appear in `Cargo.lock` as unselected optional dependencies and are never
  built.

## Catalog fonts (OFL-1.1) — fetched at run time, never distributed
status: used (sub-project 4C) by URL only: `crates/fin-fonts/catalog/catalog.json` names
upstream files by SHA-256 at pinned commits and release tags, and each machine downloads
them from there. Licence texts (checked by hand, 2026-11-06):
- Inter 4.1 (rsms/inter `docs/font-files/InterVariable.ttf`, `LICENSE.txt` at tag v4.1), SIL Open Font
  License 1.1;
- Noto Sans, Noto Sans Arabic, Noto Sans Hebrew (notofonts `latin-greek-cyrillic`, `arabic`,
  `hebrew`, `OFL.txt`), SIL Open Font License 1.1;
- Noto Sans CJK (notofonts/noto-cjk `Sans/LICENSE`), SIL Open Font License 1.1;
- Noto Color Emoji (googlefonts/noto-emoji `2D/fonts/LICENSE`), SIL Open Font License 1.1 (the
  repository's tools and images are Apache-2.0 and are not used).

## Native libraries
Native code compiled into Finisher's binaries by a crate's build script, as
`third_party/native.json` lists it (sub-project 6 spec §16.3; `scripts/check-native-deps.mjs`
checks that every such package is listed, its licence allowed and named here).

### SQLite 3.54.0 (public domain) — `libsqlite3-sys` 0.39, bundled by `rusqlite` 0.41
status: used (`fin-store`; `fin-node`'s media cache index, sub-project 6B-1), the SQLite amalgamation compiled from the crate's sources. SQLite
is dedicated to the public domain (`blessing`); `libsqlite3-sys` itself is MIT.

### BLAKE3 (CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception) — `blake3` 1
status: used, the crate's own C and assembly implementations compiled by its build script.
Finisher uses them under Apache-2.0.

### ring (Apache-2.0 AND ISC) — `ring` 0.17
status: used (sub-project 4C), its bundled C and assembly compiled by its build script; see
"ureq, rustls and ring" above.

### AWS-LC (ISC AND Apache-2.0 AND MIT AND BSD-3-Clause) — `aws-lc-sys` 0.47, `aws-lc-rs` 1.19
status: used (sub-project 8A, `fin-registry`): `tough` 0.24's signature checks and the
registry editor's ed25519 keys. `aws-lc-sys` compiles AWS-LC's bundled C and assembly with its
cc builder (on Windows x64, its bundled `prebuilt-nasm` objects); `aws-lc-rs` compiles nothing.
AWS-LC is ISC (`aws-lc-rs`: ISC AND (Apache-2.0 OR ISC)), with Apache-2.0, MIT and
BSD-3-Clause parts and parts under (Apache-2.0 OR ISC OR MIT) or (Apache-2.0 OR ISC OR MIT-0);
all of them apply.

## MPL-2.0 §3.2 — source of MPL-licensed crates
Finisher's executables include the MPL-2.0 crates listed here, unmodified. Under MPL-2.0 §3.2
their source code is available from crates.io (`https://crates.io/crates/<name>/<version>`)
and they are licensed under the Mozilla Public License 2.0
(`https://mozilla.org/MPL/2.0/`). The native build gate checks that every MPL-2.0 package in
the shipped graph is named here as `<name> <version>`.

The MPL-2.0 crates in the shipped graph, all from Project Symphonia
(`https://github.com/pdeljanov/Symphonia`; sub-project 6C, linked by `fin-codecs` for audio
containers and decoders, which only `fin-workers` links), each with its source:

- symphonia 0.6.1 (`symphonia`): `https://crates.io/crates/symphonia/0.6.1`
- symphonia-core 0.6.1 (`symphonia-core`): `https://crates.io/crates/symphonia-core/0.6.1`
- symphonia-common 0.6.1 (`symphonia-common`): `https://crates.io/crates/symphonia-common/0.6.1`
- symphonia-metadata 0.6.1 (`symphonia-metadata`): `https://crates.io/crates/symphonia-metadata/0.6.1`
- symphonia-format-riff 0.6.1 (`symphonia-format-riff`): `https://crates.io/crates/symphonia-format-riff/0.6.1`
- symphonia-format-ogg 0.6.1 (`symphonia-format-ogg`): `https://crates.io/crates/symphonia-format-ogg/0.6.1`
- symphonia-format-caf 0.6.1 (`symphonia-format-caf`): `https://crates.io/crates/symphonia-format-caf/0.6.1`
- symphonia-codec-pcm 0.6.1 (`symphonia-codec-pcm`): `https://crates.io/crates/symphonia-codec-pcm/0.6.1`
- symphonia-codec-vorbis 0.6.1 (`symphonia-codec-vorbis`): `https://crates.io/crates/symphonia-codec-vorbis/0.6.1`
- symphonia-codec-alac 0.6.1 (`symphonia-codec-alac`): `https://crates.io/crates/symphonia-codec-alac/0.6.1`
- symphonia-bundle-flac 0.6.1 (`symphonia-bundle-flac`): `https://crates.io/crates/symphonia-bundle-flac/0.6.1`
- symphonia-bundle-mp3 0.6.1 (`symphonia-bundle-mp3`): `https://crates.io/crates/symphonia-bundle-mp3/0.6.1`
- symphonia-codec-aac 0.6.1 (`symphonia-codec-aac`, Linux builds only): `https://crates.io/crates/symphonia-codec-aac/0.6.1`

One MPL-2.0 file is compiled from C++ source, unmodified: thorvg's
`src/loaders/lottie/tvgLottieInterpolator.cpp` at tag v1.1.3 (sub-project 6D, linked through
`fin-thorvg-sys`), whose source is
`https://github.com/thorvg/thorvg/blob/v1.1.3/src/loaders/lottie/tvgLottieInterpolator.cpp`.

## openai (Apache-2.0) — the built-in agent's Chat Completions transport
status: used (sub-project 7A), as an npm dependency of `finisherd` (`openai` 7.47.0, exact
pin, no runtime dependencies; its optional peers are not installed); no code is copied. It
carries request bodies Finisher builds and parses the SSE stream (`apps/finisherd/src/agent/
builtin/compat.ts`), with OpenRouter's or a local server's base URL.

## BLAKE3 (CC0-1.0 OR Apache-2.0) — test vectors
status: used (sub-project 7A): `packages/fin-node/test/hash.test.ts` embeds hashes from
BLAKE3-team/BLAKE3 `test_vectors/test_vectors.json`, used under CC0-1.0. The hashing itself is
the `blake3` crate, already a dependency, exposed through fin-node; no code is copied.

## fast-check (MIT) — property tests
status: used (sub-project 7A) as a development dependency of `finisherd` (4.10.2, with
`pure-rand`, MIT); not shipped.

## tough, spdx and semver — registries and plugin manifests (sub-project 8A)
status: used (sub-project 8A) by `fin-registry`, `fin-plugin-api`, `fin-plugin-cli` and `fin-node`,
as Cargo dependencies; no code is copied and nothing is modified.
- `tough` 0.24 (MIT OR Apache-2.0), the TUF 1.0 client and signer, without its `http` feature
  (Finisher's transports are its own). Its crypto is `aws-lc-rs` (see "AWS-LC" above), and its
  tree adds `async-recursion`, `async-trait`, `globset`, `jiff`, `olpc-cjson`, `pem`,
  `serde_plain`, `snafu`, `tokio` (rt only), `tokio-util`, `typed-path` and `url`, all listed
  under "Other Cargo dependencies" below.
- `spdx` 0.13 (**Apache-2.0** only), default features off: it parses and evaluates SPDX licence
  expressions for plugin manifests and carries the SPDX licence list's ids and flags (the list is
  published by SPDX under CC0-1.0); it carries no licence texts without its `text` feature.
- `semver` 1 (MIT OR Apache-2.0): plugin and host API versions and ranges.

## ws (MIT) — WebSocket server of `finisherd`
status: used (sub-project 8A) as an npm dependency of `finisherd` (`ws` 8.22.0, exact pin,
no runtime dependencies); no code is copied. It carries the console's and clients' sockets
(`apps/finisherd/src/upgrade.ts`); `@types/ws` (MIT) is a development dependency and is not shipped.

## jose (MIT) — DPoP proofs in `finisherd`
status: used (sub-project 5B, Task 7) as an npm dependency of `finisherd` (`jose` 6.2.14, exact
pin, no runtime dependencies); no code is copied. It verifies devices' DPoP proofs (ES256 JWS)
and computes RFC 7638 key thumbprints (`apps/finisherd/src/auth/dpop.ts`).

## Finisher plugin SDKs (MIT) — `fin-plugin-sdk` and `@finisher/plugin-sdk`
status: first-party code (sub-project 8B), MIT-licensed, not yet published (sub-project 11 publishes
them to crates.io and npm). Sub-project 8B links no new third-party code: the SDK, the argument
schema subset (`regex-automata` 0.4.18, already in the tree through `globset`; MIT OR Apache-2.0) and
the egress broker (Node's own `https` and `dns`) add no dependency beyond the "Other Cargo
dependencies" list below (the Rust SDK uses `base64` 0.23, listed there).

## Other Cargo dependencies — everything else that ships
status: used, as Cargo dependencies; no code is copied. These crates are in the shipped graph
(`scripts/check-notices.mjs`: every workspace member but the dev-only ones, normal and build
edges, for each `deny.toml` target) and are named nowhere above. They are grouped by the licence
expression in their `Cargo.toml`, with the count; each crate's licence text is its own
`LICENSE-*` file in its package on crates.io. Where the expression has an `OR`, Finisher uses the
crate under an alternative `deny.toml` allows.
`objc2-core-media`, `objc2-core-video` and `objc2-video-toolbox` (macOS only) are declared by
`fin-codecs` for VideoToolbox (sub-project 6B-1 plan Task 1), as are the Media Foundation features
of the `windows` crate (`Win32_Media_MediaFoundation`), but no code calls them yet: the
VideoToolbox and Media Foundation backends (plan Tasks 4–7) are not built. No OS framework is
listed here; none is distributed. The OS components (VideoToolbox, CoreMedia, Media Foundation)
are listed with `provider: os` in `third_party/runtime.json` instead (a deviation from 6B-1 plan
Task 22, which named them for this file).
`objc2-audio-toolbox` and `objc2-core-audio-types` (macOS only) are declared by `fin-codecs` for
AudioToolbox's AAC decoder and encoder (sub-project 6C plan Task 15); AudioToolbox itself is
listed in `third_party/runtime.json` (`provider: os`).

- MIT OR Apache-2.0 (134):
  `allocator-api2` 0.2.21, `anstyle` 1.0.14, `arrayvec` 0.7.8, `ash` 0.38.0+1.3.281,
  `base64` 0.22.1, 0.23.1, `bitflags` 2.13.2, `block-buffer` 0.12.1, `bstr` 1.13.1,
  `cc` 1.10.0, `cfg-if` 1.0.5, `clap_builder` 4.6.7, `clap_derive` 4.6.7, `clap_lex` 1.1.1,
  `clap` 4.6.7, `cmake` 0.1.58, `core-foundation-sys` 0.8.7, `core-foundation` 0.10.1,
  `cpufeatures` 0.3.1, `crc32fast` 1.5.3, `crypto-common` 0.2.2, `digest` 0.11.3,
  `displaydoc` 0.2.7, `document-features` 0.2.12, `dyn-clone` 1.0.20,
  `enumflags2_derive` 0.7.12, `enumflags2` 0.7.12, `errno` 0.3.14,
  `find-msvc-tools` 0.1.15, `font-types` 0.11.3, 0.12.7, `form_urlencoded` 1.2.2,
  `futures-channel` 0.3.34, `futures-core` 0.3.34, `futures-executor` 0.3.34,
  `futures-io` 0.3.34, `futures-macro` 0.3.34, `futures-sink` 0.3.34, `futures-task` 0.3.34,
  `futures-util` 0.3.34, `futures` 0.3.34, `getrandom` 0.2.17, 0.3.4, 0.4.3,
  `gpu-allocator` 0.28.0, `half` 2.7.1, `hashbrown` 0.16.1, 0.17.1, `hashlink` 0.12.2,
  `heck` 0.5.0, `hex` 0.4.3, `hmac` 0.13.0, `hybrid-array` 0.4.15, `idna` 1.1.0, `itoa` 1.0.18,
  `jobserver` 0.1.35, `landlock` 0.4.7, `libc` 0.2.191, `litrs` 1.0.1, `lock_api` 0.4.14, `log` 0.4.34,
  `memmap2` 0.9.12, `mp4-atom` 0.17.0, `naga-types` 30.0.1, `naga` 30.0.1, `num-bigint` 0.4.8,
  `num-complex` 0.4.6, `num-integer` 0.1.47, `num-iter` 0.1.46, `num-rational` 0.4.2,
  `num-traits` 0.2.19, `num` 0.4.3, `once_cell` 1.21.4, `openssl-probe` 0.2.2,
  `parking_lot_core` 0.9.12, `parking_lot` 0.12.5, `pastey` 0.2.3, `percent-encoding` 2.3.2,
  `pkg-config` 0.3.34, `polycool` 0.4.0, `ppv-lite86` 0.2.21, `presser` 0.3.1,
  `proc-macro2` 1.0.107, `profiling` 1.0.18, `quote` 1.0.47, `rand_chacha` 0.9.0,
  `rand_core` 0.10.1, 0.9.5, `rand` 0.9.5, `range-alloc` 0.1.5, `raw-window-metal` 1.1.0,
  `ref-cast-impl` 1.0.27, `ref-cast` 1.0.27, `regex-automata` 0.4.18, `regex-syntax` 0.8.11,
  `renderdoc-sys` 1.1.0, `rustc_version` 0.4.1, `scopeguard` 1.2.0,
  `security-framework-sys` 2.17.0, `serde_core` 1.0.229, `serde_derive_internals` 0.30.0,
  `serde_derive` 1.0.229, `serde_json` 1.0.154, `serde` 1.0.229, `shlex` 2.0.1,
  `signal-hook-registry` 1.4.8,
  `smallvec` 1.16.4, `smol_str` 0.3.7, `snafu-derive` 0.8.9, `stable_deref_trait` 1.2.1,
  `static_assertions` 1.1.0, `syn` 2.0.119, 3.0.9, `tempfile` 3.27.0,
  `thiserror-impl` 1.0.69, 2.0.21, `thiserror` 1.0.69, 2.0.21, `typenum` 1.20.1,
  `unicode-width` 0.2.3, `utf8-zero` 0.8.1, `wgpu-core-deps-apple` 30.0.1,
  `wgpu-core-deps-windows-linux-android` 30.0.1, `wgpu-core` 30.0.1, `wgpu-hal` 30.0.1,
  `wgpu-naga-bridge` 30.0.1, `wgpu-types` 30.0.1, `wgpu` 30.0.1, `widestring` 1.2.1,
  `windows-collections` 0.3.2, `windows-core` 0.62.2, `windows-future` 0.3.2,
  `windows-implement` 0.60.2, `windows-interface` 0.59.3, `windows-link` 0.2.1,
  `windows-numerics` 0.3.1, `windows-result` 0.4.1, `windows-strings` 0.5.1,
  `windows-sys` 0.52.0, 0.61.2, `windows-targets` 0.52.6, `windows-threading` 0.2.1,
  `windows_aarch64_msvc` 0.52.6, `windows` 0.62.2.
- MIT (28):
  `block2` 0.6.2, `bytes` 1.12.1, `cfg_aliases` 0.2.2, `convert_case` 0.12.0,
  `derive_more-impl` 2.1.1, `derive_more` 2.1.1, `fs_extra` 1.3.0, `napi-build` 2.6.0,
  `napi-derive-backend` 6.1.6, `napi-derive` 3.6.13, `napi-sys` 3.4.1, `napi` 3.15.0,
  `nix` 0.31.3, `objc2-encode` 4.1.0, `objc2-foundation` 0.3.2, `objc2` 0.6.5,
  `ordered-float` 5.5.1, `schemars_derive` 1.2.3, `schemars` 1.2.3, `simd-adler32` 0.3.10,
  `slab` 0.4.12, `strsim` 0.11.1, `synstructure` 0.14.0, `tracing-attributes` 0.1.31,
  `tracing-core` 0.1.36, `tracing` 0.1.44, `ulid` 1.2.1, `zmij` 1.0.23.
- Apache-2.0 OR MIT (21):
  `autocfg` 1.5.1, `bit-set` 0.10.0, `bit-vec` 0.9.1, `cmov` 0.5.4, `const-oid` 0.10.2,
  `ctor` 1.0.13, `ctutils` 0.4.7, `equivalent` 1.0.3, `fastrand` 2.5.0, `idna_adapter` 1.2.2,
  `indexmap` 2.14.2, `kurbo` 0.13.1, `linebender_resource_handle` 0.1.1, `nohash-hasher` 0.2.0,
  `pin-project-internal` 1.1.13, `pin-project-lite` 0.2.17, `pin-project` 1.1.13,
  `rustc-hash` 1.1.0, 2.1.3, `utf8_iter` 1.1.0, `utf_types` 1.0.0, `zeroize` 1.9.1.
- Unicode-3.0 (18):
  `icu_collections` 2.4.0, `icu_locale_core` 2.4.0, `icu_normalizer_data` 2.4.0,
  `icu_normalizer` 2.4.0, `icu_properties_data` 2.4.0, `icu_properties` 2.4.0,
  `icu_provider` 2.4.0, `litemap` 0.8.3, `potential_utf` 0.1.6, `tinystr` 0.8.5,
  `writeable` 0.6.4, `yoke-derive` 0.8.4, `yoke` 0.8.4, `zerofrom-derive` 0.1.8,
  `zerofrom` 0.1.8, `zerotrie` 0.2.5, `zerovec-derive` 0.11.7, `zerovec` 0.11.9.
- Unlicense OR MIT (8):
  `aho-corasick` 1.1.5, `jiff-core` 0.1.1, `jiff-static` 0.2.38, `jiff-tzdb-platform` 0.1.3,
  `jiff-tzdb` 0.1.9, `memchr` 2.8.3, `termcolor` 1.4.1, `winapi-util` 0.1.11.
- Zlib OR Apache-2.0 OR MIT (12):
  `bytemuck_derive` 1.12.1, `bytemuck` 1.25.2, `objc2-audio-toolbox` 0.3.2,
  `objc2-core-audio-types` 0.3.2, `objc2-core-foundation` 0.3.2,
  `objc2-core-graphics` 0.3.2, `objc2-core-media` 0.3.2, `objc2-core-video` 0.3.2,
  `objc2-metal` 0.3.2, `objc2-quartz-core` 0.3.2, `objc2-video-toolbox` 0.3.2,
  `tinyvec` 1.13.3.
- MIT/Apache-2.0 (5):
  `fallible-iterator` 0.3.0, `fallible-streaming-iterator` 0.1.9, `rangemap` 1.8.0,
  `vcpkg` 0.2.15, `version_check` 0.9.5.
- (MIT OR Apache-2.0) AND Unicode-3.0 (2):
  `unicode-ident` 1.0.27, `unicode-normalization` 0.1.26.
- 0BSD (2):
  `doctest-file` 1.1.1, `recvmsg` 1.0.0.
- Apache-2.0 (2):
  `codespan-reporting` 0.13.1, `spirv` 0.4.0+sdk-1.4.341.0.
- Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT (2):
  `linux-raw-sys` 0.12.1, `rustix` 1.1.6.
- Apache-2.0/MIT (3):
  `crc32c` 0.6.8, `pollster` 0.4.0, `signal-hook` 0.3.18.
- BSD-2-Clause OR Apache-2.0 OR MIT (2):
  `zerocopy-derive` 0.8.63, `zerocopy` 0.8.63.
- CC0-1.0 OR MIT-0 OR Apache-2.0 (2):
  `constant_time_eq` 0.4.2, `dunce` 1.0.5.
- Unlicense/MIT (2):
  `same-file` 1.0.6, `walkdir` 2.5.0.
- Zlib (2):
  `foldhash` 0.2.0, `slotmap` 1.1.1.
- 0BSD OR Apache-2.0 (1):
  `interprocess` 2.4.7.
- Apache-2.0 OR BSD-3-Clause (1):
  `seccompiler` 0.5.0 (Linux only: the seccomp filter of `fin-sandbox`).
- 0BSD OR MIT OR Apache-2.0 (1):
  `adler2` 2.0.1.
- ISC (1):
  `libloading` 0.8.9, 0.9.0.
- MIT OR Apache-2.0 OR Zlib (1):
  `raw-window-handle` 0.6.2.
- MIT OR Zlib OR Apache-2.0 (1):
  `miniz_oxide` 0.9.1.

