# CHM topic rendering and page indexing

Reader now uses the chapter-first reading path for multi-topic CHM books as
well as EPUBs. The current topic appears first; an immutable, bounded snapshot
then supplies exact page counts and contents positions for the other topics.
CHM topic numbers in the footer follow the selected topic.

## KOReader behavior and capability boundary

The pinned KOReader v2026.07.1 runtime enables partial rerendering only when
CREngine has a cache file and at least two `DocFragment` children. CREngine
builds those fragments for EPUB and CHM. Its source explicitly excludes FB2,
whose notes and sections use a different DOM shape, and generic HTML, which
does not identify fragment boundaries. The option description says that the
active chapter is rendered first and that a full rendering is built in the
background and reloaded after inactivity. Reader's supported boundary now
matches EPUB and CHM; other formats keep their existing chapter-first behavior
without whole-book indexing.

Pinned source: `build/parity-review/koreader-macos-reference/sources/koreader/base/thirdparty/kpvcrlib/crengine/crengine/src/lvtinydom.cpp:5303-5340` and `build/parity-review/koreader-macos-reference/sources/koreader/frontend/apps/reader/modules/readerrolling.lua:446-476, 1028-1060, 1625-1650`.

## Reader limits and integrity

Background screen-page indexing accepts a CHM snapshot up to 8 MiB, with no
more than 192 topics and no topic over 1 MiB. It verifies the source file stamp
before and after each chunk read, pins the snapshot for the worker, checks the
edition and topic order, and confirms the current topic's page count against
the foreground layout before installing the index. The CHM decoder itself
accepts files up to 32 MiB, but larger files remain chapter-local in Reader's
background index.

**Whole book first** typography is more restrictive: up to 2 MiB per CHM, 32
topics, 256 KiB of topic text, 384 total pages and 6,000 parsed elements. It
uses horizontal, paged, image-free Parley layouts, with the same bounded font
stack as EPUB preparation. When a layout exceeds a limit, the existing
chapter-first choice remains available.

The CHM library needs a seekable file. Worker snapshots are written to a
uniquely created temporary file and opened through its descriptor; the path is
unlinked immediately after opening and also removed on failure. Tests verify
that the snapshot retains the exact edition, topic order, and readable topic
content after the source path is removed.

The footer reports the active CHM topic as its chapter, so topic two displays
`Chapter 2 of 2 - Page 1 of 1` in the two-topic simulator fixture.

## Simulator evidence

The authored two-topic CHM fixture is rendered by the same Reader app and
Parley path used for simulation. The background worker's pagination and
heading coordinates match independent foreground layouts for both topics.
Whole-book typography prepares and installs both topics, and the chapter
footer advances with topic navigation.

- [Topic one](screenshots/reader-chm-topic-one.png)
- [Topic two](screenshots/reader-chm-topic-two.png)
- Tests: `session::screen_pages::background::tests::screen_pages_background_indexes_bounded_chm_topics`,
  `app::eager_typography::tests::whole_typography_prepares_bounded_chm_topics_for_chapter_first_reading`,
  and `chm::tests::snapshot_open_preserves_chm_revision_and_topic_order`.
- Focused command: `cargo test --lib --features kindle chm -- --nocapture`.

The pinned KOReader source establishes the same EPUB/CHM capability gate, but
an authored CHM runtime timing comparison remains open. The KOReader QA harness
requires at least 6 GiB free before runtime capture; this machine currently has
about 3.1 GiB free. No reference build or capture was started in this batch.
