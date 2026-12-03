<p align="center">
  <img src="assets/serein-stereo-logo.png" alt="Serein-Stereo logo" width="128" />
</p>

<h1 align="center">Serein-Stereo</h1>

<p align="center">
  <img src="docs/preview.png" alt="Serein-Stereo, a native Discord client with stereo call audio" width="900" style="max-width: 100%; height: auto;" />
</p>

<p align="center">
  <strong>Serein with stereo call audio and libopus 1.6.1, by <a href="https://github.com/BuuDevOff">BuuDevOff</a>.</strong>
</p>

<p align="center">
  <a href="https://github.com/BuuDevOff"><img src="https://img.shields.io/badge/stereo%20audio-BuuDevOff-8A2BE2" alt="Stereo audio by BuuDevOff" /></a>
  <a href="vendor/libopus_sys/SEREIN-PATCH.md"><img src="https://img.shields.io/badge/libopus-1.6.1-blue" alt="libopus 1.6.1" /></a>
  <a href="https://github.com/ViceVerse-cz/Serein"><img src="https://img.shields.io/badge/based%20on-Serein-informational" alt="Based on Serein" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green.svg" alt="License: MIT or Apache-2.0" /></a>
</p>

---

Serein-Stereo is a modified version of [Serein](https://github.com/ViceVerse-cz/Serein), the native Rust/egui Discord client. It is maintained separately by **[BuuDevOff](https://github.com/BuuDevOff)** and exists for one thing: better sound in calls.

> [!WARNING]
> **Unofficial and not endorsed by Discord.**
> Like Serein, this client talks directly to Discord's gateway and REST endpoints with your existing account. Automating a normal account outside the official OAuth2/bot API violates Discord's Terms of Service and can get the account terminated. Read the [compatibility matrix](docs/discord-compatibility.md) and the [authentication guide](docs/authentication.md) before you use it.

## What BuuDevOff changed

The stereo audio path and the codec update are the work of **[BuuDevOff](https://github.com/BuuDevOff)**.

| Area | Serein | Serein-Stereo |
|---|---|---|
| Opus codec | The snapshot bundled by the `libopus_sys` binding (1.5 series) | **libopus 1.6.1**, built from [`vendor/libopus_sys`](vendor/libopus_sys/SEREIN-PATCH.md) |
| Call audio you hear | Decoded and mixed in mono | **Stereo**: each speaker is decoded and mixed on two channels |
| Screen-share audio you hear | Sent in stereo, played in mono | **Stereo** from decoder to speakers |
| Output device | Fewest channels available | Prefers a **stereo** format |
| Microphone | Mono capture, duplicated on both channels at Maximum quality | **True stereo** from a two-channel microphone with the Studio profile |

### Stereo microphone

Choose **Settings → Voice → Input profile → Studio** with a microphone that delivers two channels. Left and right are then kept apart from the device to the Opus encoder.

Studio is the profile without noise suppression, echo cancellation, automatic gain or a sensitivity gate. Those stages only process mono, so every other profile still sends a mono capture. Use headphones with Studio: nothing removes the echo of your speakers.

For music or instruments, also pick **Microphone quality → Maximum** (stereo at 510 kb/s, constant bitrate).

### What is not verified

- No live call was made with this build. The changes are covered by synthetic tests only: encoding, decoding, channel order and the bounded buffers.
- Whether Discord's voice servers relay a stereo microphone unchanged, and whether official clients play it in stereo, is unknown.
- Only Windows was compiled. Linux and macOS are untested.
- The libopus 1.6.1 source tree was not compared with the checksum of the upstream release archive. See [`SEREIN-PATCH.md`](vendor/libopus_sys/SEREIN-PATCH.md).

## Build

There are no pre-built downloads for Serein-Stereo. Build it from source with the pinned Rust toolchain, CMake and a C/C++ compiler; Linux also needs the ALSA development headers.

```sh
cargo run --locked --release
```

To produce the package in `dist/`:

```sh
cargo xtask package
```

On Windows, a checkout path that contains a space breaks the BoringSSL build. Point Cargo at a build directory without one:

```powershell
$env:CARGO_TARGET_DIR = "C:\serein-target"; cargo xtask package
```

Platform requirements are in [docs/platform-support.md](docs/platform-support.md). Everything else works as in Serein; its documentation is kept in [docs/](docs), and the voice engine is described in [docs/voice.md](docs/voice.md) and the [voice adapter README](crates/discord-voice/README.md).

## Credits

- **[BuuDevOff](https://github.com/BuuDevOff)**: Serein-Stereo, the stereo receive and capture path, and the move to libopus 1.6.1.
- **[Serein](https://github.com/ViceVerse-cz/Serein)** and its contributors: the client this version is built on. Serein-Stereo is not affiliated with or endorsed by the Serein project; please do not report problems with this version there.
- **[Opus](https://opus-codec.org/)**: Xiph.Org Foundation and the contributors named in its license below.
- Every other bundled component is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), with license texts in [assets/licenses](assets/licenses).

## Licenses

### Serein-Stereo and Serein

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, as Serein is. The original copyright notice of the Serein contributors is retained in both files.

### Opus

Serein-Stereo statically links libopus 1.6.1. Its license is reproduced here from [`vendor/libopus_sys/opus/COPYING`](vendor/libopus_sys/opus/COPYING):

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

The Rust bindings are `opus2` 0.4.0 (MIT OR Apache-2.0) and `libopus_sys` 0.3.3 (MIT, with its earlier ISC license preserved). Their texts, with the provenance of each file, are in [assets/licenses/voice](assets/licenses/voice).
