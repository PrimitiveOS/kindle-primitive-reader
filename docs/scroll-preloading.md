# Continuous-scroll frame preloading

In EPUB continuous-scroll mode, Reader schedules adjacent screen rendering after 480 ms without a pending page turn.
It selects the next stepped viewport first and then the previous one, using the current overlap setting to calculate
the same offset as a normal Page Forward or Page Back action. At most the two neighboring screen frames are cached.

Each cached frame is identified by its rendered page ordinal and exact scroll offset. A stepped turn can reuse the
matching frame; a drag to another offset follows the normal render path. The previous frame is retained after a
stepped turn, and the next neighbor is scheduled again from the new location. The cache is discarded by the existing
layout and location reset paths.

The focused regression is
`session::tests::continuous_scroll_prefetches_the_next_screen_at_its_exact_offset`. It is authored and awaits the
deferred verification pass. Timing, memory use, overlap behavior and chapter transitions still need comparison with
the pinned KOReader runtime.
