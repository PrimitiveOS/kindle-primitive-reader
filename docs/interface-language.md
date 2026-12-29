# Reader interface language

Reader offers **English**, **Tiếng Việt (partial)**, **Català (partial)**, **العربية (partial)**, **Español (partial)**, and **日本語 (partial)** under Reading controls → Interface language, also available from the reading view's Settings group. English is the default. The choice is saved in Reader's reading controls, separately from each book's language, typography, lookup, text, and stored position. Missing or unknown locale choices fall back to English. Switching the setting does not reopen or repaginate a document. Vietnamese translates fixed headers across Reader screens, including library, reading controls, profiles, search, annotation, dictionary, export, archive, statistics, and chooser screens. Dynamic book titles and user-provided names remain unchanged.

The Vietnamese option translates reading-bar shortcuts; menu and configuration labels; all 235 static gesture-dispatcher choices with English search aliases; selection, dictionary and annotation controls; library and book-management screens; export and reading-data workflows; numeric-editor labels; the read timer and alarm controls; fixed search notices; and fixed screen headers throughout Reader. Settings search recognizes English and Vietnamese for translated menu actions. Fixed dictionary popup chrome uses Vietnamese's dedicated labels and consults the keyed catalogs for Spanish, Catalan, Japanese, and Arabic; unmapped labels retain English. Headwords, definitions, queries, source names and provider text remain unchanged. Translation is allowlisted: document text, selected quotations, book metadata, user-defined values, and dynamic or provider-generated messages remain untouched. Many descriptive messages, generated statistics dates and counts, less common editor text, dynamic status labels, and accessibility text remain English, so Vietnamese is still partial. These translations are authored for Reader; KOReader catalog strings are not copied.

Catalan covers fixed screen titles, shared controls, all 235 static gesture-dispatcher choices, the reading toolbars, page and navigation actions, typography and layout controls, footer configuration, automatic page-turn settings, text-selection settings, selection-popup actions, read timer/alarm controls, the bookmark browser with its saved-mark settings, and the complete fixed in-book search workflow with result navigation, limits, partial-search notices and failure states. Settings search maps translated controls back to their English labels, generated seconds and automatic row values retain their numeric part, and dynamic bookmark counts and delete prompts are localized. Book titles, excerpts, metadata values, filenames and user-authored notes remain unchanged. Many less common screens and descriptive messages still use English. Arabic has broad fixed-title and reading-control coverage, right-to-left application chrome, localized Selection, Chapter Navigation and Contents settings controls, and fixed search notices. Dynamic chapter levels, heading counts and automatic row values retain their numeric values and map back to English for menu search. An Arabic fallback font is bundled; runtime shaping, text fit and interaction comparison remain open.

Spanish translates core screen titles and common reading, Navigation, Search, Library, Pages, and selected-text actions. The fixed in-book search workflow now includes query controls, chapter/page result navigation, result limits, partial-search notices and failure states, in addition to empty-result, chapter-progress and missing-text-layer notices. All 235 static gesture-dispatcher choices are translated, and their Spanish labels map back to English for action search. Uncovered controls and dynamic descriptions remain in English; book text, titles, metadata, filenames, and user-authored notes are never translated.

Arabic uses right-to-left Reader chrome and translates fixed search query controls, result navigation, result limits, partial-search notices and failure states. Other uncovered controls and dynamic descriptions remain in English.

Japanese translates all 359 fixed Reader screen titles, all labels in the top-control, Pages, Navigation, Search and Library catalogs, all 235 fixed gesture-dispatcher choices, Text Style/Text Layout/View Layout controls, fixed footer/status and text-selection settings, and all fixed reading-profile controls. These labels map back to English for menu search, and numeric settings remain unchanged. Other controls and messages still use English. Book content, filenames, queries, and user-authored text are never translated. The Japanese locale is saved independently in Reader controls.

KOReader's [language list and language-change behavior](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/ui/language.lua#L1) are the reference. Vietnamese, Catalan, Arabic, Spanish, and Japanese remain partial: some runtime notices, generated date/number text, less common editor details and accessibility text stay in English. Fixed in-book search notices now have locale entries across all five catalogs. The static call-site audit reports no uncovered fixed literal keys; it does not establish locale completeness or rendering acceptance. Other interface locales, plural/number/date handling, Arabic packaged-runtime shaping, font fallback and small-screen text-fit review remain open. The frozen screenshot control inventory records its original observations and is not a current completion claim.

The UI uses the existing shared list, icons, and reading bars; no new gesture or screen geometry is introduced. Validate language persistence, fallback from unknown values, navigation/exit, glyph coverage, text fit, dark mode, and portrait/landscape before release. The latest bookmark-browser increment adds catalog regression coverage, which remains unrun; no device, screenshot, or behavioral validation was performed for it.

The static key audit's zero uncovered count means every fixed literal call key appears in at least one catalog; it does not mean each locale is complete. [`interface-language-fallback-candidates.md`](interface-language-fallback-candidates.md) lists exact fixed-string candidates absent from each locale's own keyed catalogs and tuple translation arms so localization work can be batched by language. The list is a review queue, not a runtime proof: dynamic text and delegated translation paths need manual review.

## Fixed-string audit, 2026-12-18

`scripts/audit-interface-language.py` did not read the plain `match english { "key" => ... }` arms that
Vietnamese text methods use after returning early for other locales, so it listed 277 Vietnamese strings as
English fallbacks that were in fact translated. With those arms counted, Vietnamese had three real gaps
("All collections" and two font-test labels); they are now translated (the new screen title also in
Catalan, Spanish, Japanese and Arabic, which the screen-title tests require). The audit now reports
**0 Vietnamese fixed-key candidates and 0 uncovered keys**. Catalan 522, Arabic 575, Spanish 678 and
Japanese 652 candidates remain; their catalogs use keyed tables, which the audit already reads.
Vietnamese is still listed as partial because dynamic and generated text (dates, counts, runtime notices)
is not covered by this static audit and the wording has not had a native review.

### Catalan, Arabic, Spanish and Japanese completed (owner decision 2026-12-18)

A runtime check of every audit candidate confirmed that the other four locales really fell back to English
(Arabic 668, Catalan 591, Japanese 761, Spanish 780 call sites; 694 distinct strings). The owner chose to
translate all four. The missing strings are in `src/app/interface_language/supplement.rs`: one table per
locale with the same 696 English keys, consulted only after a locale's own catalogs, at every English
fallback (`text`, the non-Vietnamese early returns, the catalog methods' final fallback,
`chapter_navigation_fixed` and `selection_settings_text`). Vietnamese never reads it. Terms follow each
locale's existing catalogs (for example Catalan *Marcadors*, *Ressaltats*, *Contingut*; Spanish
*Contenido*, *Vista rápida*; Japanese 本のマップ, ざっと読む). The audit now reports **0 fixed-key fallback
candidates in every locale** and 0 uncovered keys. These translations were written by Claude and still need
a native-speaker review; dynamic text (dates, counts, runtime notices) is outside the audit.
