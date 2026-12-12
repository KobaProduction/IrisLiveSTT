# Engine and model reference

Sizes, hashes, architecture, and exactly what each file is.

---

## The engine

| | |
|---|---|
| Name | `tinyasr` |
| Upstream | <https://github.com/dkaraush/tinyasr> |
| License | GPL-3.0-or-later |
| Language | Rust (`edition 2024`), no dependencies, `panic = "abort"` |
| Architecture | Zipformer-style streaming transducer, RNN-T / TDT, with an end-of-turn (EOU) head |
| Front end | 80-bin log-mel fbank, 16 kHz mono |
| VAD | Silero VAD v5, ONNX, run in-process |
| Chunk | 320 ms (16 encoder frames x 20 ms); streaming text is always greedy |
| Full-context | beam search, default width 4; used by the silence-aware re-decode and by whole-file mode |
| Threading | the bigger steps split over N threads, **bit-identical for any N** |
| Pinned revision | `e034289132667fa8e87dd8d474a4dc59d447b2dc` |
| C ABI | `include/tinyasr.h`, enabled with `--features c-api` |
| Android artifacts | `aarch64-linux-android` static lib → `app/src/main/cpp/prebuilt/arm64-v8a/libtinyasr.a` (27 MB) |

### Interface (what the app calls)

```
tinyasr_load(asr, asr_len, vad, vad_len, err, err_len) -> models*   // NULL + err on failure
tinyasr_free, tinyasr_version, tinyasr_chunk_ms
tinyasr_lang_count, tinyasr_lang
tinyasr_set_threads, tinyasr_set_parallel_for
tinyasr_session_new/push/finish/lang/free        // live
tinyasr_file_new/next/lang/progress/free         // whole recording
```

Events come back as JSON:

```json
[{"type":"commit","words":[{"text":"Hello,","start":0.52,"end":0.90}]}]
[{"type":"partial","open":[...],"tail":[...]}]
[{"type":"language","lang":"uk"}]
[{"type":"eou","at":3.1,"p":0.93}]
```

`join: true` on a word means "no space before it" (Khmer syllables, Chinese
characters).

---

## The model packs

All packs are Telegram documents, distributed gzip-compressed and unpacked by
the client. Byte sizes below are **uncompressed**. `tinyasr` reads both the
older **TZF2** and the newer **TZF3** generations, so every pack below works.

The current catalogue (`messages.getTranscriptionModels`, version 1) lists
**7 documents** — 5 language packs plus the VAD and the language-ID model:

| File | Languages | Bytes | Generation | SHA-256 |
|---|---|---|---|---|
| `en.tzf` (`en-ru-uk`) | en, ru, uk | 35,860,640 | TZF2 | `3316a3f320c1335b88b9e6707e954b1a3ec184cb8b24d55f14cbe6ab2dd467ed` |
| `es.tzf` (`en-es-it-pt`) | en, es, it, pt | 36,923,517 | TZF2 | `98d3abe71079ee4362ec616306937c6b06142e060aad32554ab7fa59a76d8e71` |
| `fa.tzf` (`en-fa`) | en, fa | 34,619,123 | TZF2 | `9611cbc97a151a205038d7dbb8062d1ad0c7844084706cd4eed804db2305422b` |
| `uz.tzf` (`en-ru-uz`) | en, ru, uz | 35,686,768 | TZF2 | `167e9a0e9ad389e6688bf7ac554d73c7e0c345c8df71b9c16fdf98d01748a563` |
| `km.tzf` (`en-km`) | en, km | 34,618,278 | TZF2 | `611c01616d7fe705c6e365fd4fd44b3077f30db12c169d287b1a6d54c193797b` |
| `silero_vad.onnx` | — (VAD, required) | 2,327,524 | — | `1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3` |
| `tinylid.bin` | — (language ID) | 4,428,852 | `TLID` | `36d47bdbbb0280e9eb2c73342445dd6b89707ee768d3edd32b5c07275698fd27` |

Every pack was verified by loading it into the engine built from this repo's
pinned revision; all five report `chunk_ms=320` and the expected language lists.

Upstream `dkaraush/tinyasr` also publishes newer **TZF3** generations of some of
these (`ar`, `fr-de`, `id-ms`, `zh`, and refreshed `en-fa` / `en-ru-uk`). Both
generations load; the packs above are the ones Telegram currently serves.

### Pinned upstream TZF3 models for the Rust Windows/Android preview

The model archives in upstream `dkaraush/tinyasr` commit
`e034289132667fa8e87dd8d474a4dc59d447b2dc` were decompressed and
independently SHA-256 checked on KOBA-LAPTOP on 2026-12-10. These are **not**
the older Telegram TZF2 downloads above; do not overwrite the historical
hashes with TZF3 digests. Both TZF3 packs have `TZF3` file magic.

| Pinned upstream file | Uncompressed bytes | SHA-256 |
|---|---:|---|
| `en-ru-uk.tzf` | 38,257,705 | `78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69` |
| `en-fa.tzf` | 34,619,127 | `35464d05b0f542c898a1194fb7d5abcb99f2743760abcf4dc48934e08a0583c8` |
| `silero_vad.onnx` | 2,327,524 | `1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3` |

`scripts/stage-android-models.ps1` verifies this pinned TZF3 set and stages
it under the ignored Rust target and Android Full assets.
`scripts/install-windows-models.ps1` copies verified files into the selected
Windows application data directory without overwriting existing models.

### Optional verified downloads on Windows

The Models screen can import an existing `.tzf` or `silero_vad.onnx` from disk,
or explicitly download one of the additional TZF3 models from the original
[`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) repository.
The optional catalog is pinned to commit
`e034289132667fa8e87dd8d474a4dc59d447b2dc` and independently verified
in `rust/src/infrastructure/model_catalog.rs`. It includes:

| Model | Recognition languages | Decompressed bytes | SHA-256 |
|---|---|---:|---|
| `ar.tzf` | ar and 11 Arabic dialects | 47,732,673 | `0725f1c10bd87b891e3c29f6a36ef3fa9bcdb9341279b576b53509b9008b6b72` |
| `en-es-it-pt.tzf` | en, es, it, pt | 36,923,569 | `93d31b5893148bc52012611ad0075fd84d1b51eee5b32bac8fca39fa1c8afdf3` |
| `en-km.tzf` | en, km | 34,618,350 | `5ab914b9d8e694ebfbb97483e732b0988ba2921baf4d36ce65f75182ca8d92d1` |
| `fr-de.tzf` | fr, de | 37,013,290 | `18d414e8063fc51930fde88790432d1072043f8a23962c494371471d3cdbb4dc` |
| `id-ms.tzf` | id, ms | 37,020,915 | `6cf71c6dff66da4e56b82cba4aa1b2042674cd3da3ba599e84e9fdf9b3533b3b` |
| `uz.tzf` | en, uz-Latn, uz-Latin-Russian, uz-Cyrl | 39,151,265 | `1d792a998e99f902e9fb5222efcbf9c0672bcd933f7b547f796dc5e29586058a` |
| `zh.tzf` | zh-Hans, zh-Hant | 49,852,403 | `77e634e6b16298862169df056b9f279dc9d4fd13f982eccc4f690c86a35e1bdd` |

The native catalog may use source language codes such as `ar-Levantine`,
which exceed the eight-character BCP-47 subtag convention. Iris accepts
bounded model-specific dialect labels as distinct language choices and
keeps long selections compact in the Windows OSD.

Downloads use fixed HTTPS URLs under that revision only, decode the gzip
off the UI thread, validate TZF magic and exact uncompressed length/SHA-256,
and link a verified temporary file into the user model folder without
overwriting existing files. The bundled EN/RU/UK and EN/FA packs and Silero
VAD are not re-downloaded by this optional catalog. No model or audio is
uploaded to the network. A subsequent model refresh makes a newly installed
pack selectable. Source accuracy and platform performance for additional
models still require actual audio/device tests.

The **older Telegram packs** listed above contain English as the first
language. This does **not** apply to every additional upstream TZF3 pack:
for example, Arabic, Chinese, French/German and Indonesian/Malay packs do
not advertise English. Actual language codes must be read from model metadata,
not assumed from the name.

### Container: TZF

Little-endian, self-describing, verifiable in ~40 lines of Python.

```
"TZF" + generation byte
u32 n_settings     ; n x (u16 key_len, key, i32 value)
u32 n_text         ; n x (u16 key_len, key, u16 val_len, val)   -- TZF3+
u32 n_tensors      ; per tensor: name, integer flag, dims[], and either f32
                   ; data or int4/int8 codes grouped with per-group scales
u32 n_pieces       ; n x (u16 len, piece)   -- the token inventory
```

Settings worth reading:

| Key | Meaning |
|---|---|
| `n_langs` | how many languages the pack carries |
| `lang_size` | per-language token block size (1024 typical) |
| `shared` | size of the shared prefix block (English lives here) |
| `vocab` | `shared + n_langs * lang_size` at most |
| `chunk`, `left_context` | streaming geometry |
| `n_stacks`, `encoder_dim.N`, `num_heads.N`, `downsampling_factor.N` | the Zipformer stack |

Language codes and writing rules come from `lang.K`, `lang.K.full_stop`,
`lang.K.own`, `lang.K.units`, `lang.K.ends` (TZF3+). **TZF2** packs instead use a
fixed table (`en ru uk es it pt uz fa km`) and carry no text settings; they still
load.

### Why "en" is always first

Every pack's first token block is the **shared English block**, so a mixed-audio
input has a path to English text. That is why two-language auto-detection so
readily lands on `en`, and why the app pins a language by default.

### Memory

A resident pack is roughly `30-40 MB` of weights plus working buffers; peak RSS
while loading `en-ru-uk` measured at **~93 MB** on x86-64. The app therefore
keeps exactly **one** pack loaded at a time.

---

## Audio path in the app

```
file  → MediaExtractor/MediaCodec (or a direct WAV reader) → 16 kHz mono float
mic   → AudioRecord 16 kHz PCM16 → float → 100 ms chunks → session_push
```

The engine wants mono `f32` in `[-1, 1]` at exactly 16 kHz; everything else is
converted. Windows WASAPI capture uses a causal windowed-sinc low-pass
before downsampling and sends 80 ms packets to the serialized decoder;
tinyasr's internal 320 ms model chunk is unchanged. Android's existing
capture adapter and other input formats retain their own conversion rules.
