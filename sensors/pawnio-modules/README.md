# PawnIO modules

`IntelMCHBAR.bin` is the signed module from the official PawnIO.Modules release 0.2.12
(https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12, `release_0_2_12.zip`), unchanged.
Source: `IntelMCHBAR.p` in that repository. License: LGPL-2.1-or-later (`COPYING.txt`).

SHA-256 `3f82b832d99b4aac37d2a20fdb7c9baa2a3bc0488612c9019c9484eb0e8a6eae`

The sensors helper embeds it to read the memory timings in use on Intel CPUs. The module
maps the memory controller window read-only; it has no write function.
