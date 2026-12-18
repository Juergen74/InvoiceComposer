# Test fonts

Unmodified font files under the SIL Open Font License 1.1, used only by the
tests of `composer-core`. The licence texts are next to them.

| File | Family | Outlines | Source |
|---|---|---|---|
| `Lato-Regular.ttf` | Lato 2.015 (2000 units/em) | TrueType | `github.com/google/fonts`, `ofl/lato/` |
| `SourceSans3-Regular.otf` | Source Sans 3 3.052 | CFF | npm package `source-sans` 3.52.0, `OTF/` |
| `SourceSans3-Bold.otf` | Source Sans 3 3.052 | CFF | npm package `source-sans` 3.52.0, `OTF/` |

SHA-256:

```
d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251  Lato-Regular.ttf
08df266400933d3178d081a45f94a08814c3e55b4b7dd2e0ff69cb1329f13ab6  SourceSans3-Regular.otf
7776ddb9f3eb58683e59f28d558d8896b768c2d0c80799fb3f1c56c54dfd98c9  SourceSans3-Bold.otf
```

"Lato" and "Source" are Reserved Font Names: the files must not be modified
(for example subset) under these names. A font with a restricted licence is
not committed either; the tests make one by changing `fsType` in memory.
