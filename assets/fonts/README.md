# Bundled fonts

Fonts of the new interface (`src/ui/console/theme.rs`): Inter for text,
JetBrains Mono for numbers. Both are licensed under the SIL Open Font
License 1.1; the license texts are next to the fonts (`OFL-Inter.txt`,
`OFL-JetBrainsMono.txt`).

Only the static TrueType files of the weights the interface uses are here.
egui renders a variable font at its default weight only.

| File | Project and version | Path in the release archive | Bytes | SHA-256 |
|---|---|---|---|---|
| `Inter-Regular.ttf` | Inter 4.1 | `extras/ttf/Inter-Regular.ttf` | 411640 | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` |
| `Inter-Medium.ttf` | Inter 4.1 | `extras/ttf/Inter-Medium.ttf` | 417300 | `97ad806f526e41546d46365bb3a393145f75b7b1568913db74549ad8b8dba872` |
| `Inter-SemiBold.ttf` | Inter 4.1 | `extras/ttf/Inter-SemiBold.ttf` | 419744 | `78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3` |
| `JetBrainsMono-Medium.ttf` | JetBrains Mono 2.304 | `fonts/ttf/JetBrainsMono-Medium.ttf` | 273860 | `31c92d01a8a08528b718a43addf0ad3df0af2ca4b7b3290a452f70f358e14d3d` |
| `JetBrainsMono-SemiBold.ttf` | JetBrains Mono 2.304 | `fonts/ttf/JetBrainsMono-SemiBold.ttf` | 277092 | `1b3bfa1ed5665a4ce3f9feb68d2d4e40e70bf8b4b7d9a3edd418f321b4e166a0` |
| `OFL-Inter.txt` | Inter 4.1 | `LICENSE.txt` | 4380 | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |
| `OFL-JetBrainsMono.txt` | JetBrains Mono 2.304 | `OFL.txt` | 4399 | `30f0c136e3c88e422d0791acd97238870f9054a9729bc34cf2ff0d4ed8cac4ad` |

Sources, downloaded on 2026-11-11:

- Inter 4.1: <https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip> (33707794 bytes)
- JetBrains Mono 2.304: <https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip> (5622857 bytes)
