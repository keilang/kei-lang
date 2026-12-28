# Trust eligibility of merged PRs

Generated weekly by `tools/trust_rate.py`. See [ADR 0096](adr/0096-trust-rate.md).

Excluded 24 of 269 merged PRs because they lacked a matching CI review.
Each remaining PR contributes its latest GitHub Actions review. Eligibility measures
whether the change could skip human review, regardless of who approved it.

| Merged PRs with a CI review | Trust eligible |
|---|---:|
| Recorded (review-level) | 2/107 (1.9%) |
| Estimated (no review-level) | 26/138 (18.8%) |

| Blocker (PRs, may overlap) | Recorded level | Estimated level |
|---|---:|---:|
| `contract_added` | 80 | 91 |
| `helper_open` | 84 | 43 |
| `uncovered_file` | 100 | 0 |
| `behavior_open` | 50 | 47 |
| `read_item` | 24 | 37 |
| `trusted_base` | 57 | 4 |
| `io_changed` | 34 | 25 |
| `unproved_obligation` | 53 | 1 |
| `contract_changed` | 34 | 17 |
| `extern` | 12 | 31 |
| `ci` | 27 | 2 |
| `capability_added` | 1 | 0 |

Recorded rates use the CI review level. Older reviews count as eligible only if
both `needs-approval` and the Read these section are absent. This can overestimate
eligibility because older reviews omit path rules, uncovered files and, before X13,
approval requirements. A dash means there are no reviews in that group.

Each blocker counts once per PR. Before X17 we infer kinds from approval markers,
item titles and level explanations. `read_item` covers other items to read.
`unknown` means CI recorded a non-trust level without a recognizable reason.

## Per PR

| PR | Level | Blockers |
|---:|---|---|
| [#270](https://github.com/keilang/kei-lang/pull/270) | normal | `behavior_open`, `contract_added`, `helper_open`, `io_changed`, `read_item`, `uncovered_file` |
| [#269](https://github.com/keilang/kei-lang/pull/269) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#268](https://github.com/keilang/kei-lang/pull/268) | normal | `contract_added`, `read_item`, `uncovered_file` |
| [#267](https://github.com/keilang/kei-lang/pull/267) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open` |
| [#266](https://github.com/keilang/kei-lang/pull/266) | normal | `behavior_open`, `contract_added`, `helper_open`, `read_item`, `uncovered_file` |
| [#265](https://github.com/keilang/kei-lang/pull/265) | normal | `contract_added`, `helper_open`, `uncovered_file` |
| [#264](https://github.com/keilang/kei-lang/pull/264) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `uncovered_file` |
| [#263](https://github.com/keilang/kei-lang/pull/263) | normal | `contract_added`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file` |
| [#262](https://github.com/keilang/kei-lang/pull/262) | normal | `contract_added`, `helper_open`, `uncovered_file` |
| [#261](https://github.com/keilang/kei-lang/pull/261) | normal | `contract_added`, `helper_open`, `uncovered_file` |
| [#260](https://github.com/keilang/kei-lang/pull/260) | normal | `contract_added`, `helper_open`, `uncovered_file` |
| [#259](https://github.com/keilang/kei-lang/pull/259) | normal | `uncovered_file` |
| [#258](https://github.com/keilang/kei-lang/pull/258) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#257](https://github.com/keilang/kei-lang/pull/257) | normal | `contract_added`, `uncovered_file` |
| [#256](https://github.com/keilang/kei-lang/pull/256) | normal | `behavior_open`, `contract_added`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#255](https://github.com/keilang/kei-lang/pull/255) | normal | `contract_added`, `read_item`, `uncovered_file` |
| [#254](https://github.com/keilang/kei-lang/pull/254) | normal | `uncovered_file` |
| [#253](https://github.com/keilang/kei-lang/pull/253) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#252](https://github.com/keilang/kei-lang/pull/252) | normal | `behavior_open`, `helper_open`, `uncovered_file` |
| [#251](https://github.com/keilang/kei-lang/pull/251) | normal | `io_changed`, `uncovered_file` |
| [#250](https://github.com/keilang/kei-lang/pull/250) | normal | `uncovered_file` |
| [#249](https://github.com/keilang/kei-lang/pull/249) | normal | `behavior_open`, `contract_added`, `helper_open`, `uncovered_file` |
| [#248](https://github.com/keilang/kei-lang/pull/248) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#247](https://github.com/keilang/kei-lang/pull/247) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#246](https://github.com/keilang/kei-lang/pull/246) | normal | `extern`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#245](https://github.com/keilang/kei-lang/pull/245) | normal | `uncovered_file` |
| [#244](https://github.com/keilang/kei-lang/pull/244) | normal | `helper_open`, `uncovered_file` |
| [#243](https://github.com/keilang/kei-lang/pull/243) | normal | `behavior_open`, `helper_open`, `trusted_base` |
| [#242](https://github.com/keilang/kei-lang/pull/242) | normal | `uncovered_file` |
| [#241](https://github.com/keilang/kei-lang/pull/241) | normal | `helper_open`, `uncovered_file` |
| [#240](https://github.com/keilang/kei-lang/pull/240) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#239](https://github.com/keilang/kei-lang/pull/239) | normal | `contract_added`, `extern`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#238](https://github.com/keilang/kei-lang/pull/238) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#237](https://github.com/keilang/kei-lang/pull/237) | normal | `behavior_open`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#236](https://github.com/keilang/kei-lang/pull/236) | normal | `contract_added`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#235](https://github.com/keilang/kei-lang/pull/235) | normal | `behavior_open`, `contract_added`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#234](https://github.com/keilang/kei-lang/pull/234) | normal | `contract_added`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#233](https://github.com/keilang/kei-lang/pull/233) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#232](https://github.com/keilang/kei-lang/pull/232) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#231](https://github.com/keilang/kei-lang/pull/231) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#230](https://github.com/keilang/kei-lang/pull/230) | normal | `behavior_open`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#229](https://github.com/keilang/kei-lang/pull/229) | normal | `behavior_open`, `contract_added`, `helper_open`, `uncovered_file`, `unproved_obligation` |
| [#228](https://github.com/keilang/kei-lang/pull/228) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file` |
| [#227](https://github.com/keilang/kei-lang/pull/227) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#226](https://github.com/keilang/kei-lang/pull/226) | normal | `io_changed` |
| [#225](https://github.com/keilang/kei-lang/pull/225) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `read_item`, `uncovered_file` |
| [#224](https://github.com/keilang/kei-lang/pull/224) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `uncovered_file`, `unproved_obligation` |
| [#223](https://github.com/keilang/kei-lang/pull/223) | normal | `contract_added`, `helper_open`, `uncovered_file` |
| [#222](https://github.com/keilang/kei-lang/pull/222) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `uncovered_file` |
| [#221](https://github.com/keilang/kei-lang/pull/221) | normal | `contract_added`, `helper_open`, `io_changed`, `uncovered_file`, `unproved_obligation` |
| [#220](https://github.com/keilang/kei-lang/pull/220) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#219](https://github.com/keilang/kei-lang/pull/219) | normal | `uncovered_file` |
| [#218](https://github.com/keilang/kei-lang/pull/218) | normal | `uncovered_file` |
| [#217](https://github.com/keilang/kei-lang/pull/217) | normal | `uncovered_file` |
| [#216](https://github.com/keilang/kei-lang/pull/216) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file` |
| [#215](https://github.com/keilang/kei-lang/pull/215) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file` |
| [#214](https://github.com/keilang/kei-lang/pull/214) | normal | `capability_added`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#213](https://github.com/keilang/kei-lang/pull/213) | normal | `ci`, `contract_added`, `extern`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#212](https://github.com/keilang/kei-lang/pull/212) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `uncovered_file`, `unproved_obligation` |
| [#211](https://github.com/keilang/kei-lang/pull/211) | trust | — |
| [#210](https://github.com/keilang/kei-lang/pull/210) | trust | — |
| [#209](https://github.com/keilang/kei-lang/pull/209) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#208](https://github.com/keilang/kei-lang/pull/208) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#207](https://github.com/keilang/kei-lang/pull/207) | normal | `contract_added`, `uncovered_file` |
| [#206](https://github.com/keilang/kei-lang/pull/206) | normal | `contract_added`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file` |
| [#205](https://github.com/keilang/kei-lang/pull/205) | normal | `contract_added`, `contract_changed`, `helper_open`, `uncovered_file` |
| [#204](https://github.com/keilang/kei-lang/pull/204) | normal | `contract_added`, `uncovered_file` |
| [#203](https://github.com/keilang/kei-lang/pull/203) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#202](https://github.com/keilang/kei-lang/pull/202) | normal | `behavior_open`, `extern`, `helper_open`, `uncovered_file` |
| [#201](https://github.com/keilang/kei-lang/pull/201) | normal | `contract_added`, `extern`, `read_item`, `trusted_base`, `uncovered_file` |
| [#200](https://github.com/keilang/kei-lang/pull/200) | normal | `ci`, `contract_added`, `helper_open`, `uncovered_file`, `unproved_obligation` |
| [#199](https://github.com/keilang/kei-lang/pull/199) | normal | `ci`, `contract_added`, `helper_open`, `io_changed`, `uncovered_file`, `unproved_obligation` |
| [#198](https://github.com/keilang/kei-lang/pull/198) | normal | `contract_added`, `contract_changed`, `helper_open`, `uncovered_file`, `unproved_obligation` |
| [#197](https://github.com/keilang/kei-lang/pull/197) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#196](https://github.com/keilang/kei-lang/pull/196) | normal | `contract_added`, `uncovered_file` |
| [#195](https://github.com/keilang/kei-lang/pull/195) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#194](https://github.com/keilang/kei-lang/pull/194) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#193](https://github.com/keilang/kei-lang/pull/193) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#192](https://github.com/keilang/kei-lang/pull/192) | normal | `contract_added`, `helper_open`, `io_changed`, `uncovered_file` |
| [#191](https://github.com/keilang/kei-lang/pull/191) | normal | `behavior_open`, `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#190](https://github.com/keilang/kei-lang/pull/190) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file` |
| [#189](https://github.com/keilang/kei-lang/pull/189) | normal | `ci`, `uncovered_file` |
| [#188](https://github.com/keilang/kei-lang/pull/188) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#187](https://github.com/keilang/kei-lang/pull/187) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#186](https://github.com/keilang/kei-lang/pull/186) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#185](https://github.com/keilang/kei-lang/pull/185) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#184](https://github.com/keilang/kei-lang/pull/184) | normal | `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#183](https://github.com/keilang/kei-lang/pull/183) | normal | `contract_added`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#182](https://github.com/keilang/kei-lang/pull/182) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#181](https://github.com/keilang/kei-lang/pull/181) | normal | `contract_added`, `helper_open`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#180](https://github.com/keilang/kei-lang/pull/180) | normal | `ci`, `uncovered_file` |
| [#179](https://github.com/keilang/kei-lang/pull/179) | normal | `behavior_open`, `ci`, `contract_added`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#178](https://github.com/keilang/kei-lang/pull/178) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#177](https://github.com/keilang/kei-lang/pull/177) | normal | `uncovered_file` |
| [#176](https://github.com/keilang/kei-lang/pull/176) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#175](https://github.com/keilang/kei-lang/pull/175) | normal | `behavior_open`, `ci`, `helper_open`, `io_changed`, `uncovered_file` |
| [#174](https://github.com/keilang/kei-lang/pull/174) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file` |
| [#173](https://github.com/keilang/kei-lang/pull/173) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#172](https://github.com/keilang/kei-lang/pull/172) | normal | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#171](https://github.com/keilang/kei-lang/pull/171) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `read_item`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#170](https://github.com/keilang/kei-lang/pull/170) | normal | `ci`, `contract_added`, `helper_open`, `io_changed`, `uncovered_file`, `unproved_obligation` |
| [#169](https://github.com/keilang/kei-lang/pull/169) | normal | `behavior_open`, `ci`, `helper_open`, `uncovered_file` |
| [#168](https://github.com/keilang/kei-lang/pull/168) | normal | `ci`, `helper_open`, `io_changed`, `uncovered_file` |
| [#167](https://github.com/keilang/kei-lang/pull/167) | normal | `behavior_open`, `ci`, `contract_added`, `contract_changed`, `helper_open`, `io_changed`, `trusted_base`, `uncovered_file`, `unproved_obligation` |
| [#166](https://github.com/keilang/kei-lang/pull/166) | normal | `ci`, `extern`, `helper_open`, `trusted_base`, `uncovered_file` |
| [#165](https://github.com/keilang/kei-lang/pull/165) | normal | `behavior_open`, `ci`, `extern`, `trusted_base` |
| [#164](https://github.com/keilang/kei-lang/pull/164) | Estimated non-trust | `trusted_base` |
| [#163](https://github.com/keilang/kei-lang/pull/163) | normal | `behavior_open`, `ci`, `extern`, `helper_open`, `io_changed`, `trusted_base` |
| [#162](https://github.com/keilang/kei-lang/pull/162) | Estimated non-trust | `behavior_open`, `ci`, `extern`, `trusted_base` |
| [#161](https://github.com/keilang/kei-lang/pull/161) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `read_item`, `trusted_base` |
| [#160](https://github.com/keilang/kei-lang/pull/160) | Estimated non-trust | `behavior_open`, `ci`, `contract_added`, `extern`, `trusted_base` |
| [#159](https://github.com/keilang/kei-lang/pull/159) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#158](https://github.com/keilang/kei-lang/pull/158) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `helper_open`, `read_item` |
| [#157](https://github.com/keilang/kei-lang/pull/157) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#156](https://github.com/keilang/kei-lang/pull/156) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#155](https://github.com/keilang/kei-lang/pull/155) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `helper_open` |
| [#154](https://github.com/keilang/kei-lang/pull/154) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#153](https://github.com/keilang/kei-lang/pull/153) | Estimated non-trust | `behavior_open`, `contract_added` |
| [#152](https://github.com/keilang/kei-lang/pull/152) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `io_changed` |
| [#151](https://github.com/keilang/kei-lang/pull/151) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#150](https://github.com/keilang/kei-lang/pull/150) | Estimated non-trust | `contract_added`, `helper_open`, `io_changed` |
| [#149](https://github.com/keilang/kei-lang/pull/149) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#148](https://github.com/keilang/kei-lang/pull/148) | Estimated trust | — |
| [#147](https://github.com/keilang/kei-lang/pull/147) | Estimated non-trust | `contract_added` |
| [#146](https://github.com/keilang/kei-lang/pull/146) | Estimated non-trust | `behavior_open`, `contract_changed`, `helper_open`, `io_changed`, `read_item` |
| [#145](https://github.com/keilang/kei-lang/pull/145) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `helper_open` |
| [#144](https://github.com/keilang/kei-lang/pull/144) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#143](https://github.com/keilang/kei-lang/pull/143) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#142](https://github.com/keilang/kei-lang/pull/142) | Estimated trust | — |
| [#141](https://github.com/keilang/kei-lang/pull/141) | Estimated non-trust | `behavior_open` |
| [#140](https://github.com/keilang/kei-lang/pull/140) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#138](https://github.com/keilang/kei-lang/pull/138) | Estimated trust | — |
| [#137](https://github.com/keilang/kei-lang/pull/137) | Estimated non-trust | `contract_added`, `extern`, `io_changed` |
| [#136](https://github.com/keilang/kei-lang/pull/136) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#135](https://github.com/keilang/kei-lang/pull/135) | Estimated trust | — |
| [#134](https://github.com/keilang/kei-lang/pull/134) | Estimated trust | — |
| [#133](https://github.com/keilang/kei-lang/pull/133) | Estimated non-trust | `contract_added` |
| [#132](https://github.com/keilang/kei-lang/pull/132) | Estimated trust | — |
| [#131](https://github.com/keilang/kei-lang/pull/131) | Estimated non-trust | `behavior_open` |
| [#130](https://github.com/keilang/kei-lang/pull/130) | Estimated trust | — |
| [#129](https://github.com/keilang/kei-lang/pull/129) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `io_changed`, `read_item` |
| [#128](https://github.com/keilang/kei-lang/pull/128) | Estimated non-trust | `contract_added`, `extern` |
| [#127](https://github.com/keilang/kei-lang/pull/127) | Estimated trust | — |
| [#126](https://github.com/keilang/kei-lang/pull/126) | Estimated non-trust | `contract_added`, `extern` |
| [#125](https://github.com/keilang/kei-lang/pull/125) | Estimated non-trust | `behavior_open`, `io_changed` |
| [#124](https://github.com/keilang/kei-lang/pull/124) | Estimated non-trust | `behavior_open` |
| [#123](https://github.com/keilang/kei-lang/pull/123) | Estimated non-trust | `contract_added` |
| [#122](https://github.com/keilang/kei-lang/pull/122) | Estimated trust | — |
| [#121](https://github.com/keilang/kei-lang/pull/121) | Estimated non-trust | `contract_added` |
| [#120](https://github.com/keilang/kei-lang/pull/120) | Estimated non-trust | `helper_open` |
| [#119](https://github.com/keilang/kei-lang/pull/119) | Estimated non-trust | `contract_added` |
| [#118](https://github.com/keilang/kei-lang/pull/118) | Estimated trust | — |
| [#117](https://github.com/keilang/kei-lang/pull/117) | Estimated trust | — |
| [#116](https://github.com/keilang/kei-lang/pull/116) | Estimated non-trust | `contract_added` |
| [#115](https://github.com/keilang/kei-lang/pull/115) | Estimated non-trust | `contract_added`, `io_changed` |
| [#114](https://github.com/keilang/kei-lang/pull/114) | Estimated non-trust | `behavior_open` |
| [#113](https://github.com/keilang/kei-lang/pull/113) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `io_changed` |
| [#112](https://github.com/keilang/kei-lang/pull/112) | Estimated non-trust | `io_changed` |
| [#111](https://github.com/keilang/kei-lang/pull/111) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open`, `io_changed` |
| [#110](https://github.com/keilang/kei-lang/pull/110) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#109](https://github.com/keilang/kei-lang/pull/109) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open`, `io_changed` |
| [#108](https://github.com/keilang/kei-lang/pull/108) | Estimated non-trust | `io_changed` |
| [#107](https://github.com/keilang/kei-lang/pull/107) | Estimated non-trust | `behavior_open`, `contract_changed`, `helper_open`, `io_changed` |
| [#106](https://github.com/keilang/kei-lang/pull/106) | Estimated non-trust | `contract_added`, `helper_open`, `io_changed` |
| [#105](https://github.com/keilang/kei-lang/pull/105) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `io_changed` |
| [#104](https://github.com/keilang/kei-lang/pull/104) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open`, `io_changed` |
| [#103](https://github.com/keilang/kei-lang/pull/103) | Estimated non-trust | `contract_added`, `contract_changed`, `helper_open`, `io_changed` |
| [#102](https://github.com/keilang/kei-lang/pull/102) | Estimated non-trust | `helper_open` |
| [#101](https://github.com/keilang/kei-lang/pull/101) | Estimated non-trust | `contract_added`, `contract_changed`, `helper_open`, `io_changed` |
| [#100](https://github.com/keilang/kei-lang/pull/100) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open` |
| [#99](https://github.com/keilang/kei-lang/pull/99) | Estimated non-trust | `contract_added`, `helper_open`, `io_changed` |
| [#98](https://github.com/keilang/kei-lang/pull/98) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `io_changed` |
| [#97](https://github.com/keilang/kei-lang/pull/97) | Estimated non-trust | `helper_open` |
| [#96](https://github.com/keilang/kei-lang/pull/96) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#95](https://github.com/keilang/kei-lang/pull/95) | Estimated non-trust | `behavior_open`, `contract_added`, `read_item`, `unproved_obligation` |
| [#94](https://github.com/keilang/kei-lang/pull/94) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#93](https://github.com/keilang/kei-lang/pull/93) | Estimated non-trust | `behavior_open`, `helper_open` |
| [#92](https://github.com/keilang/kei-lang/pull/92) | Estimated non-trust | `contract_added`, `helper_open`, `read_item` |
| [#91](https://github.com/keilang/kei-lang/pull/91) | Estimated non-trust | `contract_added` |
| [#90](https://github.com/keilang/kei-lang/pull/90) | Estimated non-trust | `contract_added`, `extern`, `io_changed` |
| [#89](https://github.com/keilang/kei-lang/pull/89) | Estimated non-trust | `contract_added` |
| [#88](https://github.com/keilang/kei-lang/pull/88) | Estimated non-trust | `contract_added` |
| [#87](https://github.com/keilang/kei-lang/pull/87) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open`, `read_item` |
| [#86](https://github.com/keilang/kei-lang/pull/86) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `read_item` |
| [#85](https://github.com/keilang/kei-lang/pull/85) | Estimated non-trust | `behavior_open`, `contract_added`, `helper_open`, `read_item` |
| [#84](https://github.com/keilang/kei-lang/pull/84) | Estimated non-trust | `behavior_open`, `contract_added`, `read_item` |
| [#83](https://github.com/keilang/kei-lang/pull/83) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `io_changed`, `read_item` |
| [#82](https://github.com/keilang/kei-lang/pull/82) | Estimated non-trust | `behavior_open`, `helper_open`, `io_changed` |
| [#81](https://github.com/keilang/kei-lang/pull/81) | Estimated trust | — |
| [#80](https://github.com/keilang/kei-lang/pull/80) | Estimated non-trust | `behavior_open`, `contract_added`, `contract_changed`, `extern`, `helper_open`, `io_changed` |
| [#79](https://github.com/keilang/kei-lang/pull/79) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `io_changed`, `read_item` |
| [#78](https://github.com/keilang/kei-lang/pull/78) | Estimated non-trust | `behavior_open`, `contract_added`, `extern`, `helper_open`, `read_item` |
| [#77](https://github.com/keilang/kei-lang/pull/77) | Estimated non-trust | `contract_added`, `read_item` |
| [#76](https://github.com/keilang/kei-lang/pull/76) | Estimated non-trust | `contract_added` |
| [#75](https://github.com/keilang/kei-lang/pull/75) | Estimated non-trust | `contract_added`, `contract_changed`, `read_item` |
| [#74](https://github.com/keilang/kei-lang/pull/74) | Estimated non-trust | `contract_added`, `read_item` |
| [#73](https://github.com/keilang/kei-lang/pull/73) | Estimated trust | — |
| [#72](https://github.com/keilang/kei-lang/pull/72) | Estimated non-trust | `contract_added` |
| [#71](https://github.com/keilang/kei-lang/pull/71) | Estimated trust | — |
| [#70](https://github.com/keilang/kei-lang/pull/70) | Estimated non-trust | `contract_added`, `read_item` |
| [#69](https://github.com/keilang/kei-lang/pull/69) | Estimated trust | — |
| [#68](https://github.com/keilang/kei-lang/pull/68) | Estimated trust | — |
| [#67](https://github.com/keilang/kei-lang/pull/67) | Estimated non-trust | `contract_added`, `extern` |
| [#66](https://github.com/keilang/kei-lang/pull/66) | Estimated trust | — |
| [#65](https://github.com/keilang/kei-lang/pull/65) | Estimated non-trust | `contract_added`, `contract_changed`, `extern`, `read_item` |
| [#64](https://github.com/keilang/kei-lang/pull/64) | Estimated non-trust | `contract_added` |
| [#63](https://github.com/keilang/kei-lang/pull/63) | Estimated trust | — |
| [#62](https://github.com/keilang/kei-lang/pull/62) | Estimated trust | — |
| [#61](https://github.com/keilang/kei-lang/pull/61) | Estimated trust | — |
| [#60](https://github.com/keilang/kei-lang/pull/60) | Estimated non-trust | `contract_added`, `read_item` |
| [#59](https://github.com/keilang/kei-lang/pull/59) | Estimated non-trust | `contract_added` |
| [#58](https://github.com/keilang/kei-lang/pull/58) | Estimated non-trust | `contract_added`, `contract_changed` |
| [#57](https://github.com/keilang/kei-lang/pull/57) | Estimated non-trust | `contract_added`, `extern` |
| [#56](https://github.com/keilang/kei-lang/pull/56) | Estimated non-trust | `contract_added` |
| [#55](https://github.com/keilang/kei-lang/pull/55) | Estimated non-trust | `contract_added`, `read_item` |
| [#54](https://github.com/keilang/kei-lang/pull/54) | Estimated trust | — |
| [#53](https://github.com/keilang/kei-lang/pull/53) | Estimated trust | — |
| [#52](https://github.com/keilang/kei-lang/pull/52) | Estimated non-trust | `contract_added`, `read_item` |
| [#51](https://github.com/keilang/kei-lang/pull/51) | Estimated non-trust | `contract_added` |
| [#50](https://github.com/keilang/kei-lang/pull/50) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#49](https://github.com/keilang/kei-lang/pull/49) | Estimated non-trust | `contract_added` |
| [#48](https://github.com/keilang/kei-lang/pull/48) | Estimated non-trust | `contract_added` |
| [#47](https://github.com/keilang/kei-lang/pull/47) | Estimated non-trust | `contract_added`, `extern` |
| [#46](https://github.com/keilang/kei-lang/pull/46) | Estimated non-trust | `contract_added` |
| [#45](https://github.com/keilang/kei-lang/pull/45) | Estimated trust | — |
| [#44](https://github.com/keilang/kei-lang/pull/44) | Estimated trust | — |
| [#43](https://github.com/keilang/kei-lang/pull/43) | Estimated non-trust | `contract_added`, `contract_changed`, `extern`, `read_item` |
| [#42](https://github.com/keilang/kei-lang/pull/42) | Estimated non-trust | `contract_added`, `read_item` |
| [#41](https://github.com/keilang/kei-lang/pull/41) | Estimated non-trust | `contract_added`, `contract_changed`, `extern`, `read_item` |
| [#40](https://github.com/keilang/kei-lang/pull/40) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#39](https://github.com/keilang/kei-lang/pull/39) | Estimated non-trust | `contract_added`, `contract_changed`, `extern`, `read_item` |
| [#38](https://github.com/keilang/kei-lang/pull/38) | Estimated non-trust | `contract_added` |
| [#37](https://github.com/keilang/kei-lang/pull/37) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#36](https://github.com/keilang/kei-lang/pull/36) | Estimated non-trust | `contract_added` |
| [#35](https://github.com/keilang/kei-lang/pull/35) | Estimated non-trust | `contract_added`, `read_item` |
| [#34](https://github.com/keilang/kei-lang/pull/34) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#33](https://github.com/keilang/kei-lang/pull/33) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#32](https://github.com/keilang/kei-lang/pull/32) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#31](https://github.com/keilang/kei-lang/pull/31) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#30](https://github.com/keilang/kei-lang/pull/30) | Estimated trust | — |
| [#29](https://github.com/keilang/kei-lang/pull/29) | Estimated non-trust | `contract_added`, `contract_changed`, `read_item` |
| [#28](https://github.com/keilang/kei-lang/pull/28) | Estimated non-trust | `contract_added`, `extern`, `read_item` |
| [#27](https://github.com/keilang/kei-lang/pull/27) | Estimated non-trust | `contract_added`, `read_item` |
| [#26](https://github.com/keilang/kei-lang/pull/26) | Estimated trust | — |
| [#25](https://github.com/keilang/kei-lang/pull/25) | Estimated non-trust | `contract_added`, `read_item` |
