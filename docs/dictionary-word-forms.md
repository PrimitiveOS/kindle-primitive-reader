# Looking up inflected words

Long-press a word on the page and tap Dictionary. If an enabled dictionary has an entry for the selected spelling or an alias, Reader shows that entry. When Word forms is on, Reader also tries common English or supported Japanese inflections in that dictionary. For example, selecting *carried* can open the headword *carry*. When those steps find nothing and Fuzzy search is on, Reader searches the enabled dictionaries for up to ten similar spellings. The popup stays over the book while results arrive. Closing it returns to the selected word. Save word remains a separate action.

The English fallback also proposes dictionary forms for adverbs and
comparatives, such as *happily* → *happy*, *happiest* → *happy*,
*bigger* → *big*, and *wider* → *wide*. Literal and previously available
candidate matches retain their order. These newly added forms await integrated
and device testing; they do not imply a complete English morphological model.

## Japanese polite and honorific forms

The current unverified candidate also resolves common polite i-adjective forms
such as `高くありませんでした` to `高い`, and na-adjective or noun copulas
such as `静かではありませんでした` to `静か`. For respectful or humble
phrases, it removes the productive `お`/`ご` prefix and applies the corresponding
verb-stem or `する` noun rule. Examples include `お読みしました` and
`お読みになっていました` → `読む`, and `ご利用になりました` → `利用する`.
Common request and benefactive phrases also reduce through `ください` and
`いただく`: `お読みください` → `読む`, `ご確認ください` and
`ご確認いただきました` → `確認する`, and `ご利用いただけませんでした`
→ `利用する`. These suffixes are considered only after an `お` or `ご`
prefix, so standalone `ください` and `いただく` remain literal lookups. Each
result remains only a bounded lookup candidate; an installed dictionary must
contain the exact headword before Reader shows it. Direct conjugations rank
ahead of candidates that require multiple auxiliary reductions. Original
selected text and its reading anchor are never rewritten.

Reader now unwraps the bounded humble `おVいたす` and `ごNいたす`
constructions through listed polite, negative, past, te-form and plain
inflections. For example, `お待ちいたしました` can propose `待つ`,
`お電話いたしました` can propose `電話する`, and `ご案内いたします`
can propose `案内する`. The `ご` path proposes only a `する` verbal noun;
the `お` path suppresses the Japan Foundation's listed exceptions (`あげる`,
`もらう`, `言う`, `する` and `見る`). These are bounded lookup candidates,
so the installed dictionary still decides whether the headword exists. Focused
regressions are authored but unrun, and full-corpus comparison remains open.
The construction and its restrictions are described in the [Japan Foundation
grammar note](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00089/ja/render.do).

The parallel formal `お/ご…申し上げる` pattern now unwraps common plain,
te-form, polite, negative and past forms. For example,
`お読み申し上げております` can propose `読む`, while
`ご案内申し上げます` and `ご説明申し上げました` can propose
`案内する` and `説明する`. The prefix is required; the underlying headword
must still exist in an installed dictionary. Regression cases are authored but
unrun. The Agency for Cultural Affairs documents `お/ご…申し上げる` as a
productive humble form and gives `御案内申し上げる` and
`御説明申し上げる` as examples ([敬語の指針](https://www.bunka.go.jp/seisaku/kokugo/hokoku/pdf/keigo_tosin.pdf?abtest=true#page=30)).

Respectful `おVなさる` and `ごNなさる` forms now use a separate bounded
reducer for common plain, te-form, polite, negative and past inflections. For
example, `お読みなさいます` can propose `読む` and `ご確認なさいました`
can propose `確認する`. A prefix is required and dictionary lookup remains
authoritative. Focused regressions are authored but unrun. The Japan Foundation
specifically lists both patterns and their polite `なさいます` form
([尊敬の意味を持つ動詞](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00088/ja/render.do));
the Agency for Cultural Affairs documents the general respectful construction
([敬語の指針](https://www.bunka.go.jp/seisaku/bunkashingikai/kokugo/hokoku/pdf/keigo_tosin.pdf?device=c#page=27)).
The compound `お/ご…になっていらっしゃる` pattern is also reduced through
common polite, negative and past endings; for example,
`お読みになっていらっしゃいます` can propose `読む`. The Agency for
Cultural Affairs gives `お読みになっていらっしゃる` as a respectful
progressive example ([敬語の基本](https://www.bunka.go.jp/seisaku/kokugo_nihongo/kokugo_shisaku/keigo/chapter4/detail.html)).

The candidate also reduces common te/de auxiliary phrases before deconjugating
the underlying verb, including `食べてください` → `食べる`,
`読んでいただきました` → `読む`, `読んでもらえた` → `読む`,
`読んでくれた` → `読む`, and `書いてみました` → `書く`. It covers common
request, benefactive, trial, aspect, and motion auxiliaries in bounded forms.
The expanded candidate also unwraps connective `ながら` / `つつ` forms such as
`読みながら` and `読みつつあります`, and common te/de trial, preparation and
completion forms such as `読んでみたかった`, `書いておきたかった`, and
`読んでしまいたい`. It accepts these auxiliaries only after a te/de stem.
Desiderative `V-てほしい` / `V-でほしい` clauses now reduce through that
same te/de boundary. Bounded endings cover hiragana and kanji
`ほしい / 欲しい`, common negative, past, conditional and polite inflections,
and explanatory forms such as `教えてほしいんですが`. Thus `見てほしい`,
`食べてほしくない` and `聞いて欲しくなかったです` can propose `見る`,
`食べる` and `聞く`. These remain lookup candidates only; the installed
dictionary must contain the exact headword. The Japan Foundation documents
`V-てほしい` as saying what the speaker wants another person to do
([Irodori, Pre-Intermediate Lesson 11](https://www.irodori.jpf.go.jp/assets/data/pre-intermediate/pdf/ZZ_L11.pdf#page=22)).
Focused regression cases are authored but unrun; the full candidate-corpus
comparison remains open.
The progressive/resultative `V-ている` / `V-でいる` auxiliary now unwraps
common polite, negative, conditional, and te-form inflections before verb
deconjugation. The humble/literary `V-ておる` / `V-でおる` forms use the same
bounded path. Examples include `読んでいませんでした` → `読む`,
`食べていなくて` → `食べる`, `話していましたか` → `話す`, and
`泳いでおりました` → `泳ぐ`. The te/de ending is checked before reduction,
so unrelated copula phrases are not treated as progressive verbs. These remain
lookup candidates; the exact headword must exist in an installed dictionary.
The focused Kindle-feature Mac-simulator Japanese morphology module passes
12/12, including these composed-auxiliary cases; the complete KOReader
morphology comparison remains open.

Common spoken contractions of the progressive `V-ている` / `V-でいる`
construction now use a separate bounded rule. It covers forms such as
`食べてる`, `読んでた`, `食べてない`, `泳いでません`, and
`話してなかった`, restoring the te/de form before ordinary verb reduction.
Question-mark forms are also accepted. This does not import KOReader's GPL
Yomichan rule table; the candidate still has to match an installed dictionary
entry. The Japanese morphology module passes 12/12 and includes focused checks
for `食べてる` and `読んでた`; the full contracted-ending matrix and KOReader
morphology corpus remain unverified.

The independent Japanese reducer also handles common inflections of the
contempt auxiliary `やがる`, including its attachment to a verb's continuative
stem and to te/de forms. For example, `読みやがった` can propose `読む`,
`食べていやがりました` can propose `食べる`, and
`勉強しやがりませんでした` can propose `勉強する`. The contracted
`Vて/でやがる` and uncontracted `Vて/でいやがる` spellings retain both their
compound candidate and the underlying verb candidate. Only an exact entry in
an enabled dictionary is shown; the selection remains unchanged. This is an
independently authored bounded rule, not copied Yomichan data. Kotobank describes
the auxiliary's te/de contraction, and Japanese verb references classify
`やがる` as a godan auxiliary attached to the continuative form ([Kotobank](https://kotobank.jp/word/%E3%82%84%E3%81%8C%E3%82%8B-647625),
[Wiktionary](https://en.wiktionary.org/wiki/%E3%82%84%E3%81%8C%E3%82%8B)).
The focused candidate regression passes 1/1, and the Reader-level simulator
workflow selects `噛みやがった`, opens the exact `噛む` entry, and restores the
source selection and reading position. Captures: [selection](screenshots/japanese-yagaru/yagaru-selection.png)
and [definition](screenshots/japanese-yagaru/yagaru-dictionary.png). The full
KOReader corpus comparison remains open.

## Repeated action listings

The bounded candidate generator now handles repeated-action phrases joined by
`たり` / `だり`, including a following inflection of `する`. For example,
`食べたり飲んだりします` can propose `食べる` and `飲む`, and
`見たり聞いたりしていました` can propose `見る` and `聞く`. A single
`Vたり` or `Vだり` clause continues through the existing conjugation rules.
The listing rule requires at least two nonempty verb clauses, accepts up to
seven clauses, and leaves exact headword validation to the installed
dictionary. The `repeated_tari_listings_offer_each_completed_verb` simulator
regression passes as part of the Japanese morphology module (12/12); broader
morphology and false-positive comparison remain open.
The distinct result-state construction `V-てある` / `V-である` now reduces
common plain, past, conditional and polite forms too. For example,
`貼ってありました`, `調べてありますか`, and `置いてあった` can propose
`貼る`, `調べる`, and `置く`. The reducer preserves the te/de boundary and
leaves exact headword validation to the installed dictionary; it does not
collapse this meaning into the separate `V-ている` aspect rule. The Japan
Foundation documents `V-てあります` for intentional resulting states and
completed preparation ([BTS00124](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00124/ja/render.do)).
Focused regressions are authored but unrun; the full candidate-corpus
comparison remains open.
Higher-politeness i-adjective negatives such as `高くはありませんでした`
and `高くございませんでした`, plus classical suppositional forms such as
`高かろう` and `よかろう`, also reduce to bounded dictionary candidates.
Colloquial negative `ねえ` / `ねぇ` / `ねー` forms reduce through `ない` before
the verb or adjective step. The candidate also handles classical adjective
endings such as `美しき` → `美しい`, `しげ` forms such as `悲しげ` → `悲しい`,
productive i-adjective nominalizations such as `高さ` → `高い` and `優しさ` →
`優しい`, as well as common `-み` derivatives such as `深み` → `深い` and
approximate `-め` forms such as `大きめ` → `大きい`. These suffixes can also
occur in lexicalized words, so they remain candidates that require an exact
installed dictionary entry. Kana-final negative imperatives such as `読むな` →
`読む` are also supported.
The bounded reducer also recognizes selected casual long-e spellings, including
`すげえ / すげー` → `すごい`, `うるせえ` → `うるさい`, `やべえ` → `やばい`,
`たけえ` → `たかい`, and `見てえ` → `見る`. It handles the contracted
`うっせぇ` spelling and common `つええ`, `こええ`, `はええ` and `ちげえ`
forms. This covers selected productive patterns rather than every colloquial
pronunciation. The candidate must still exist exactly in an enabled dictionary.
A [phonological analysis of colloquial Japanese](https://web.stanford.edu/group/cslipublications/cslipublications/site/JKONLINE/30/JK30WholePDF.pdf#page=94)
describes vowel coalescence in i-adjectives, including `すごい` → `すげえ`.
These regression cases are authored but unrun; full-corpus comparison remains
open.
Appearance nouns in `-げ` also propose bounded adjective or noun candidates:
`悲しげ` and `楽しげ` can resolve to `悲しい` and `楽しい`; `不安げ` can
resolve to `不安`; and `賢げ` or `寒げ` can resolve to `賢い` or `寒い`.
The Agency for Cultural Affairs lists `げ` among suffixes attached to words
derived from inflecting words and gives `悲しげ` / `苦しげ` as examples
([送り仮名の付け方, 通則4](https://www.bunka.go.jp/kokugo_nihongo/sisaku/joho/joho/kijun/naikaku/okurikana/honbun04.html)).
These remain lookup candidates; the enabled dictionary decides whether a
headword is present. Focused regressions are authored but unrun, and corpus
comparison remains open.
Common adverbial i-adjective forms such as `高く` → `高い` and `早く` → `早い`
are also proposed, including `良く` / `よく` spellings and compounds such as
`かっこよく` → `かっこいい`. These remain bounded lookup candidates and are
shown only when an enabled dictionary contains the resulting headword.
Negative appearance forms such as `高くなさそうでした` also reduce to
`高い`; the irregular `よくなさそう` and `かっこよくなさそう` retain the
`いい` / `よい` dictionary-headword alternatives.
Common obligation and compulsion phrases now reduce through their negative
verb stem, including `読まなくてはならない`, `食べなければいけない`,
`勉強しないといけない`, `読まなきゃならない`, and
`食べなくっちゃいけない`. The same bounded path covers
`読まずにはいられない`, `食べないではいられない`, and
`使わざるを得ない`.
The classical negative connective `Vずに` is also reduced through its negative
verb stem: `食べずに` → `食べる`, `読まずに` → `読む`, `勉強せずに` →
`勉強する`, and `来ずに` → `来る`. The irregular `あらずに` proposes `ある`;
godan causatives such as `行かせずに` retain `行かせる` without inventing a
`行かする` candidate. These are lookup candidates and still require an exact
installed dictionary entry. The Japan Foundation documents `Vず（に）` as
equivalent to `Vないで` ([material BMA00030](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00030/ja/render.do)).
The related `V(dictionary form) + ことなく / ことなくして` pattern now keeps
the preceding verb phrase available for lookup: `休むことなく` → `休む` and
`捨て去ることなく` → `捨て去る`. Its `事なく` spellings receive the same
bounded treatment. An Irodori reading uses `捨て去ることなく` in an example
of retaining a native language ([DNE00009](https://www.kyozai.jpf.go.jp/kyozai/material/DNE00009/ja/render.do)).
Literary negative auxiliaries in `Vぬ` are also reduced from their bounded
irrealis stems: `読まぬ` → `読む`, `食べぬ` → `食べる`, `勉強せぬ` →
`勉強する`, `来ぬ` → `来る`, and `あらぬ` → `ある`. Because `ぬ` can also
be a completive auxiliary, these are candidates only; dictionary presence
does not establish the intended grammatical reading. The National Institute
for Japanese Language and Linguistics classifies negative `ぬ` in its
[historical corpus morphology rules](https://clrd.ninjal.ac.jp/chj/doc/unidic-MLJ_rulebook_v1_1.pdf#page=216).
The unchanged-state construction `Vた / Vない`, `Aい`, `ANな` or `Nの + まま`
now exposes its retained verb, adjective or noun as a lookup candidate. Bounded
continuations cover `ままで`, `ままにする`, `ままにしておく` and
`ままになっている`; for example, `立ったままでした` → `立つ`,
`そらないまま` → `そる`, `静かなまま` → `静か`, and
`ワイシャツのまま` → `ワイシャツ`. Exact dictionary presence remains
required. The [Japan Foundation documents these attachment forms and state
preservation uses](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00025/ja/render.do).
The bounded `うちに` connector also retains dictionary-form, `ている` and
`ない` predicates, plus `Aい`, `ANな` and `Nの` attachments for ordinary
deinflection. Examples include `乗っているうちに` → `乗る`,
`降らないうちに` → `降る`, `明るいうちに` → `明るい`,
`元気なうちに` → `元気`, and `朝のうちに` → `朝`. These are lookup
candidates only; an enabled dictionary must contain the exact headword. The
[Japan Foundation grammar note](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00065/ja/render.do)
documents these predicate classes and the `Vないうちに` pattern.
For a bounded interval, `間に` also retains dictionary-form and `ている`
verbs, i-adjectives, na-adjectives and `Nの` phrases; negative verbs are
excluded because the same grammar reference distinguishes `Vないうちに`
from `あいだに`. Examples include `乗っている間に` → `乗る`,
`泳ぐ間に` → `泳ぐ`, `元気な間に` → `元気`, `若い間に` → `若い`, and
`夏の間に` → `夏`. These are candidates only; the installed dictionary
validates each headword. Short accidental matches such as `仲間に` do not
lose the final `間` as a false verb candidate.
Before-action phrases now retain `V(dictionary form) + 前に / まえに` and
`Nの + 前に / まえに`, so `寝るまえに` → `寝る`, `入る前に` → `入る`,
and `旅行の前に` → `旅行`. The bounded rule rejects negative forms, as
well as accidental endings in `名前に` and `午前に`. The Japan Foundation
documents dictionary-form verbs and `Nの` attachment, and distinguishes
`Vないうちに` from an unsupported `Vないまえに`
([BTS00130](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00130/ja/render.do)).
The bounded `かぎり / 限り` family now retains condition and information-scope
predicates through `かぎりは`, `かぎりでは`, and negative `ないかぎり` forms.
It keeps `Nの` and `ANな` connectors, `Nである`, and direct time/quantity
noun candidates, so `生きている限りは` → `生きる`, `あやまらない限り` →
`あやまる`, `知るかぎりでは` → `知る`, `人間である限り` → `人間`, and
`今日限り` → `今日` can reach ordinary dictionary lookup. Candidate matches
do not resolve lexical sense; an enabled dictionary must contain the exact
headword. The Japan Foundation lists these structures and examples in
[BMA00033](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00033/ja/render.do).
The related partial-negative construction `とは限らない` now preserves its
preceding predicate or noun, including common polite, past, question and
connective endings. For example, `行ったとは限らない` can propose `行く`,
while `学生とは限りませんでした` can propose `学生`. These remain bounded
lookup candidates; the Japan Foundation documents `とは限らない` with
`必ずしも` in [BMA00015](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00015/ja/render.do).
The related `N / V(dictionary form) + につれて / につれ` change construction
now keeps the preceding noun or verb available to ordinary dictionary lookup:
`たつにつれて` → `たつ`, `近づくにつれ` → `近づく`, and
`発展につれて` → `発展`. These bounded candidates do not infer the larger
sentence's meaning, and exact dictionary presence remains required. The Japan
Foundation documents the noun and dictionary-form verb attachments and the
paired-change meaning in
[BMA00034](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00034/ja/render.do).
The related `N / V(dictionary form) + にしたがって / にしたがい` construction
also keeps the preceding noun or verb available to lookup, with the common
kanji forms `に従って / に従い`. Thus `高まるにしたがって` can propose
`高まる`, `成長に従って` can propose `成長`, and `進むに従い` can propose
`進む`. The selected passage is unchanged and an installed dictionary must
contain the exact headword. A Japan Foundation writing-method resource uses
the related-change form `信頼関係が高まるにしたがって` ([Unit 2, Part 2](https://www.jpf.go.jp/j/urawa/j_rsorcs/methods/dl/composition_p4_01.pdf#page=6)).
The related `Nに伴って / に伴い` and kana `Nにともなって / にともない`
forms now remove only the construction's final `に` and keep the preceding
noun phrase for lookup. The attributive `Nに伴う / に伴った` and kana forms
also retain the noun when selected before its modified headword. Examples are
`多機能化に伴って` → `多機能化`, `人口増加にともない` → `人口増加`, and
`人口増加に伴う` → `人口増加`. These candidates do not alter the selection.
Japan Foundation Irodori materials use the forms in examples about toilet
controls and the spread of anime songs ([TIPS, p. 22](https://www.irodori.jpf.go.jp/assets/data/TIPS_all.pdf#page=98),
[Elementary 2, Lesson 1](https://www.irodori.jpf.go.jp/assets/data/elementary02/pdf/Z_L01.pdf#page=20)).
The bounded `うえに / 上に` reducer preserves preceding adjective, copular and
noun candidates for the additive construction, including `安いうえに` →
`安い`, `静かなうえに` → `静か`, and `全米でベストセラーになった上に` →
`なる`. The same written form can be locative (`地図の上にも`), so these are
only dictionary-validated lookup candidates and do not determine sentence
sense. The Japan Foundation documents `うえ/うえに` in its [grammar
inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do)
and provides the additive example `ベストセラーになった上に` in [DCH00004](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00004/ja/render.do).
Temporal `とき / 時` phrases now retain common dictionary, `ている`, past,
negative and i-adjective forms, along with `ANな` and `Nの` connectors. Thus
`歩いているとき` → `歩く`, `歩いた時に` → `歩く`,
`降らないとき` → `降る`, `元気なとき` → `元気`, and
`学生の時` → `学生`. The reducer keeps only bounded predicate endings and
requires dictionary validation for each candidate. The Japan Foundation's
[Irodori grammar reference](https://www.irodori.jpf.go.jp/assets/data/Grammar_all.pdf#page=114)
documents these verb, noun and adjective attachment classes.
Event-sequence phrases also preserve `Vてから` and `Vた後で`, `後に`, `あとで`
or `あとに` for the ordinary te/de or past-form reducer. For example,
`描いてから` → `描く`, `読んでから` → `読む`, and `食べた後で` → `食べる`.
The `後` forms require a preceding past-form ending, which leaves time-noun
phrases such as `仕事の後で` alone. The Japan Foundation documents
[`Vてから`](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00132/ja/render.do)
and [`Vたあとで`](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00129/ja/render.do).
The prerequisite construction also retains the preceding te/de verb in
`Vてからでないと`, `Vてからでなければ`, and the conversational
`Vてからじゃないと / じゃなければ`, including when the selected clause
continues with a negative result predicate. For example, `確認してからでないと
使えません` proposes `確認する`. A preceding te/de form and a bounded negative
continuation are required, so ordinary noun phrases such as `昼からでないと`
and positive-result phrases are not treated as verbs; the installed dictionary
remains the final check. See this [grammar reference for
てからでないと](https://bunpro.jp/ja/grammar_points/%E3%81%A6%E3%81%8B%E3%82%89%E3%81%A7%E3%81%AA%E3%81%84%E3%81%A8).
Contrastive `のに` clauses now retain a bounded preceding predicate for normal
deconjugation, while nouns and na-adjectives use `なのに`. For example,
`寝坊したのに` → `寝坊する`, `高くないのに` → `高い`, and
`静かなのに` / `学生なのに` → `静か` / `学生`. These are lookup candidates
only and require exact dictionary entries. The Japan Foundation describes
[`のに`](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00029/ja/render.do)
as joining a factual or assumed first clause to a contrastive second clause.
Written contrastive `ものの` clauses now retain the preceding plain predicate;
nouns and na-adjectives also accept `であるものの` and `なものの`, and the
discourse form `とはいうものの` preserves its preceding clause. Examples:
`勉強したものの` → `勉強する`, `安いものの` → `安い`,
`有名なものの` → `有名`, and `学生であるものの` → `学生`. Dictionary
presence validates every candidate. The [Japan Foundation describes
`ものの` clause attachment](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00058/ja/render.do).
Common negative advice and necessity phrases now reduce too, including
`読まないほうがいい`, `食べない方がよい`, `食べなくてもいい`,
`使わなくてもよい`, and polite past negatives such as
`読まなかったです`. Negative connective requests such as
`読まないでください` reduce through the existing bounded te/de auxiliary
path. These remain candidate-only forms and require an exact installed
dictionary headword.
Permission and prohibition clauses now preserve the underlying verb's te/de
form through common predicates: `読んでもいいですか` → `読む`,
`泳いでも構いません` → `泳ぐ`, `辞書を見てはいけません` → `見る`, and
`試験中に話してはならない` → `話す`. The bounded rules also handle common
`ちゃ / じゃ` contractions such as `走っちゃだめ` and `読んじゃいけません`.
These forms are lookup candidates only; a matching installed dictionary entry
is still required. The Japan Foundation lists `Vてもいい` and `Vてはいけない`
as common permission and prohibition patterns ([material KML00052](https://www.kyozai.jpf.go.jp/kyozai/material/KML00052/ja/render.do)).
Concessive `も` is also retained when it follows a recognized te/de form, so
`食べても`, `読んでも`, `食べなくても` and `高くても` can reach their verb or
i-adjective dictionary forms. A bounded `でも` candidate covers noun and
na-adjective clauses such as `山でも` and `静かでも`. These are candidates
only; dictionary lookup confirms the headword. The Japan Foundation documents
`Vても` as a hypothetical concessive condition ([material BTS00107](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00107/ja/render.do)).
Advice clauses ending in `べき` now retain a preceding dictionary-form verb
through common plain, polite, past, negative and question copulas, and through
the `べきこと` modifier. This includes the shortened suru-verb spelling:
`勉強すべきではなかった` can propose `勉強する`, while
`話すべきですか` can propose `話す`. The Japan Foundation documents `V`
dictionary-form attachment, `する`/`す` alternatives, and `べきだった` /
`べきではなかった` forms ([grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00044/ja/render.do)).
These are bounded lookup candidates; dictionary presence is still required,
and full-corpus comparison remains open.
The classical auxiliary `べし` also contributes dictionary-form candidates in
its prohibitive and continuative forms: `欠くべからざるもの` can propose
`欠く`, `行くべからず` can propose `行く`, and `帰るべく` can propose
`帰る`. The shortened `すべからず` form can propose `する`; exact enabled-
dictionary lookup remains authoritative. These are independently authored
candidate transformations, not copied deinflection tables. The National
Institute for Japanese Language and Linguistics lists the `べからず / べく /
べし / べき` forms and gives `欠くべからざるもの` as an example
([BESHI](https://mmsrv.ninjal.ac.jp/kamus/data/item183.html)). Regression
cases are authored but unrun; full-corpus comparison remains open.
Classical negative auxiliary `ず` now contributes candidates from bounded
`ざる` forms as well: `読まざる` → `読む`, `食べざりし` → `食べる`,
`書かざれど` → `書く`, and standalone `読まざれ` → `読む`. Common
obligation endings in both `ざるを得ない` and `ざるをえない` are reduced
through the same verb-stem rules, including past and polite forms. These
transformations remain dictionary candidates, not
claims about the sentence's intended reading; exact installed-dictionary
entries decide what appears. NINJAL corpus annotation identifies `ざる` as an
adnominal form of auxiliary `ず` ([morphological rulebook](https://clrd.ninjal.ac.jp/chj/doc/unidic-MLJ_rulebook_v1_1.pdf#page=216)); its Kamakura corpus rules identify `ざれ` as an inflected form of `ず` ([morphology rules](https://clrd.ninjal.ac.jp/chj/doc/morph_kamakura_v1_0.pdf#page=65)). NINJAL's grammar reference describes `ざるを得ない` as attaching to a verb's irrealis form ([grammar study](https://repository.ninjal.ac.jp/record/2322/files/gdghgz_200103.pdf#page=245)). The focused regression is authored but unrun; full-corpus comparison remains open.
Ease and difficulty forms ending in `やすい` and `にくい` now reduce through
the preceding verb's masu-stem. For example, `動かしやすい` can propose
`動かす`, `使いにくい` can propose `使う`, and inflected forms such as
`見やすかった` and `書きにくくない` reach the same bounded rule after the
existing adjective reductions. The Japan Foundation's Irodori grammar note
documents these suffixes on the masu-stem ([lesson 12](https://www.irodori.jpf.go.jp/assets/data/Grammar_all.pdf#page=164)).
The candidate still requires an exact dictionary entry; corpus comparison is
open.
The reducer now also strips the masu-stem difficulty constructions `〜がたい`
and `〜づらい`, including the common kanji spellings `〜難い` and `〜辛い`.
Thus `読みがたい`, `理解し難い`, `読みづらい`, and `待ち辛い` can propose
`読む`, `理解する`, `読む`, and `待つ`; adjective inflections such as
`食べづらかった` are normalized first. The literal adjective remains a
candidate, and a dictionary entry is still required. Lexicalized `ありがたい`
is guarded so it cannot create an unrelated `ある` candidate. These are
bounded morphology rules, not a complete Japanese deinflection corpus.
The distinction between these masu-stem compounds, including the `難い` and
`辛い` spellings, is described in [Tae Kim's Japanese grammar guide](https://guidetojapanese.org/jp_grammar_guide.pdf#page=185).
Positive advice clauses ending in `たほうがいい` / `た方がいい` now retain
the preceding `Vた` form through common plain, polite and past endings, with
`よ` / `ね`, `と思う` and an optional final question particle. Existing verb
rules then recover the headword, for example `持って行ったほうがいい` →
`持って行く`, `開けた方がいいですか` → `開ける`, and
`書いたほうがいいと思います` → `書く`. The Japan Foundation describes
advice using the verb's past form and contrasts it with `Vないほうがいい`
([grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00119/ja/render.do)).
These remain bounded candidates, not rewrites of the selected phrase.
Suggestion clauses ending in `Vばいい` and `Vばどうですか`, plus the regret
form `Vばよかった`, now retain the conditional and pass it through the
existing conjugation rules. For example, `読めばいいですか` can propose
`読む`, `話せばどうですか` can propose `話す`, and
`食べればよかったのに` can propose `食べる`. The Japan Foundation documents
conditional suggestions and the past `Vばよかった` regret form
([conditional `ば` grammar](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00018/ja/render.do)).
The bounded reductions also compose with existing aspect and negative-verb
rules, so `もっと勉強していればよかったのに` can propose `勉強する` and
`買わなければよかった` can propose `買う`. These are lookup candidates only;
an enabled dictionary still has to contain the exact headword, and the selected
passage remains unchanged.
Advice questions and suggestions ending in `Vたらいい` and `Vたらどうですか`
now retain the `Vたら` clause before applying the existing past and verb
rules. Examples include `食べたらいいですか` → `食べる`,
`行ったらどうですか` → `行く`, and `泳いだらいかがですか` → `泳ぐ`.
Polite variants and common aspect or negative forms are handled through the
same bounded path. These remain lookup candidates only; the exact installed
dictionary headword is required. The Japan Foundation documents both
`Vたらいい` advice questions and `Vたらどうですか` suggestions
([grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00108/ja/render.do)).
Result and relief phrases ending in `Vて / Vでよかった` now retain the
preceding te/de form for the existing verb rules. Bounded plain, polite and
explanatory endings accept the Japanese comma, as in Irodori's
`いろいろなところに行けて、よかったです`, which can propose `行く`.
Potential, negative and ordinary te/de forms follow the same existing
deconjugation path. These candidates still require an exact enabled-dictionary
entry; full Japanese-corpus comparison remains open ([Japan Foundation,
Irodori Grammar, Lesson 6](https://www.irodori.jpf.go.jp/assets/data/Grammar_all.pdf#page=140)).
Common compound verbs with `始める`, `出す`, `続ける` and `終わる` now reduce
to the preceding masu-stem and its bounded dictionary-form candidates. This
also covers inflected compounds through existing verb morphology, for example
`飲み始めました` → `飲む`, `書き続けている` → `書く`,
`使い終わった` → `使う`, and `泣き出した` → `泣く`. The Japan Foundation
documents `Vます-stem + 終わります` and lists the related `始めます`,
`出します` and `続けます` constructions ([grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00081/ja/render.do)).
Dictionary presence remains required, and full-corpus comparison is open.
Additional productive compound endings now reduce to candidates for the
preceding verb: mutual `合う` (`話し合った` → `話す`), repetition `直す`
(`買い直した` → `買う`), inability `かねる / 兼ねる`
(`読みかねた` → `読む`), completion or continuation `抜く`, `通す`, `切る`,
`尽くす` and `終える` (`読み抜いた` → `読む`, `書き通した` → `書く`,
`使い切った` → `使う`, `やり尽くした` → `やる`, `読み終えた` → `読む`),
plus `つける`, `慣れる` and `まくる` (`呼びつけた` → `呼ぶ`,
`見慣れた` → `見る`, `走りまくった` → `走る`).
The Rikkyo study surveys these productive compound-verb suffixes across its
intermediate and advanced textbooks ([pp. 60–62](https://www2.rikkyo.ac.jp/web/i7nobuko/2015/20155YK.pdf#page=6)).
Lexicalized compounds can share the same shapes, so the reducer proposes a
headword but does not decide the compound's sense. Direct lookup and exact
dictionary presence remain required. Regressions are authored but unrun.
The morphology also reduces productive `Vます-stem + 出る` and possibility
`Vます-stem + 得る / うる` compounds. For example, `流れ出た` can propose
`流れる`, `起こり得ない` can propose `起こる`, and `あり得た` can propose
`ある`. A corpus productivity study includes `-出る` and `-得る` among the
productive second verbs and describes `-得る` as a possibility/aspect form
with broad verb compatibility ([Asao, pp. 3–4](https://asaokitan.net/papers/Asao07_LSJ134_productivity.pdf#page=3)).
These are dictionary candidates only; lexicalized readings remain possible.
Additional compound endings handle missed, delayed, incomplete, mistaken,
difficult and repeated actions: `言いそびれた` can propose `言う`,
`乗り遅れた` → `乗る`, `書き忘れた` → `書く`, `食べ残した` → `食べる`,
`読み誤った` → `読む`, `考えあぐねた` → `考える`, and `聞き飽きた` → `聞く`.
The Asao productivity study includes `-そびれる`, `-遅れる`, `-忘れる`,
`-残す`, `-誤る`, `-あぐねる` and `-飽きる` in its survey of Japanese
compound endings ([paper](https://asaokitan.net/papers/Asao07_LSJ134_productivity.pdf#page=3)).
These candidates keep the compound's direct lookup available and do not claim
to resolve its lexicalized sense.
The same reducer now handles productive missed-action compounds ending in
`損なう`, `損ねる` and `損ずる`. For example, `書き損なった` can propose
`書く`, `言い損ねている` can propose `言う`, and `勉強し損じました` can
propose `勉強する`; the bounded `ずる` rule first normalizes its common `じる`
inflections. The Rikkyo study lists these endings among compound verbs taught
at the advanced level. Lexicalized senses remain possible, so these are
additional lookup candidates, not a claim about context; the original selected
word and exact installed dictionary entry remain authoritative
([Rikkyo University study, pp. 62–63](https://www2.rikkyo.ac.jp/web/i7nobuko/2015/20155YK.pdf#page=8)).
Regressions are authored but unrun, and full-corpus comparison remains open.
The bounded Japanese lookup also reduces inceptive `Vます-stem + かける`
forms, including `読みかける` → `読む`, `読みかけた` → `読む`, and
`読みかけている` → `読む`. It also handles nominal `読みかけ`, predicative
`読みかけだ`, and modifier `読みかけの` spellings. The Rikkyo study describes `かける` as both an
inceptive compound element and part of lexicalized compounds such as
`話しかける`, so Reader retains the direct spelling and treats the preceding
verb only as an additional dictionary candidate; it does not infer the
compound's contextual meaning
([Rikkyo University study, pp. 62–63](https://www2.rikkyo.ac.jp/web/i7nobuko/2015/20155YK.pdf#page=8)).
All results require an exact installed dictionary entry. Regression cases are
authored but unrun, and the full Japanese candidate corpus remains open.
The suffix inventory now also covers the remaining commonly described
syntactic compound elements `かかる`, `きる`, and `こなす`, alongside the
existing start, continuation, completion, failure, retry, habit, reciprocal,
and possibility endings. It accepts both `そこなう / 損なう` and
`そこねる / 損ねる`, plus `損じる`, so `読みそこなった`,
`食べそこねました`, `書き損じた`, `殺されかかる`, `読みきった`, and
`乗りこなした` can propose the preceding verb. This wider inventory follows
the National Institute for Japanese Language and Linguistics' description of
compound-verb suffix families; the source distinguishes these productive
syntactic compounds from its separate lexical-compound database. A suffix
match remains only a candidate: literal compound lookup stays available, and
an installed dictionary must contain the exact proposed headword
([NINJAL Compound Verb Lexicon, syntactic/lexical distinction and suffix
families](https://www2.ninjal.ac.jp/vvlexicon/about.html#syntactic-and-lexical-compound-verbs)).
Regression cases are authored but unrun; the full corpus comparison remains
open.
Compound removal composes with the existing bounded verb rules: passive and
causative V1 forms, honorific `おVになり`, and a preceding `Vてしまい` can
then reduce in later lookup steps. The maximum reduction depth is six to allow
a polite compound ending and several V1 layers; the 128-candidate limit still
bounds breadth. This covers examples such as
`殺されかかる` → `殺す`, `歩かせ続ける` → `歩く`,
`お忘れになりかける` → `忘れる`, and `食べてしまいかける` → `食べる`.
The five-step `読ませてしまいかけました` case also reaches `読む`.
The NINJAL description explicitly allows passive, causative, honorific and
`V-て V` material in the first-verb position. Reader bounds the chain by its
deinflection depth and candidate limits; the exact dictionary entry still
determines whether a proposed headword is offered
([NINJAL Compound Verb Lexicon](https://www2.ninjal.ac.jp/vvlexicon/about.html#syntactic-and-lexical-compound-verbs)).
These regression cases are authored but unrun.
Third-person desire with `Vたがる` now reduces to the underlying verb, and
inflected forms reach the same bounded rule through ordinary conjugation
handling: `行きたがっています` can propose `行く`, and
`勉強したがる` can propose `勉強する`. The Japan Foundation describes
`V-たがる` as attaching to `V-たい` to express another person's desire
([Irodori lesson 12](https://www.irodori.jpf.go.jp/assets/data/pre-intermediate/pdf/ZZ_L12.pdf#page=31)).
These are lookup candidates only and still require an exact dictionary entry.
Method nouns ending in `Vかた` / `V方` now reduce through the preceding
masu-stem: `書き方` can propose `書く`, `使いかた` can propose `使う`, and
`食べ方` can propose `食べる`. The Japan Foundation's Marugoto grammar
reference describes `V-かた` as attaching to the form left after removing
`ます` and expressing a method or procedure
([grammar reference](https://a2.marugotoweb.jp/ja/grammar/description/009.html)).
The exact dictionary entry remains authoritative.
Common tendency clauses ending in `Vがち` now reduce through the preceding
masu-stem: `休みがち` can propose `休む`, `遅れがち` can propose `遅れる`,
and `勉強しがち` can propose `勉強する`. The Japan Foundation describes
`Vがち` as attaching to the form left after removing `ます` and expressing a
recurring tendency ([grammar reference](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00068/ja/render.do)).
These remain bounded candidates and require an exact dictionary entry.
Polite questions now reduce through common verb endings (`食べますか`),
polite negative or past-negative endings (`読まなかったですか`), adjective
forms (`高くないですか`), and noun/na-adjective copulas
(`静かではありませんか`). The same bounded path covers respectful
`お/ご + i-stem + になる` questions such as `お読みになりますか`, and
te/de requests or benefactives such as `読んでいただけませんか`,
`読んでくれませんでしたか`, `読んでみませんか`, `読んでおきませんか`,
and `ご確認くださいませんか`. The question particle is considered only
after a listed, bounded auxiliary ending; Reader does not strip it from
arbitrary headwords. These are candidate spellings only; Reader still requires
an exact installed dictionary entry. Regression cases are authored and remain
unrun.
Godan e-row imperatives such as `読め` and `書け` now propose `読む` and
`書く`; compound `する` commands such as `勉強しろ` and `勉強せよ` propose
`勉強する`, and Kanji `来い` is supported in compound commands. The
command-specific handling suppresses the invalid ichidan candidate
`勉強しる`. Volitional phrases followed by `とする` also reduce through the
auxiliary, including `読もうとしていた` → `読む`, `食べようとしました` →
`食べる`, `しようとしている` → `する`, and `来ようとした` → `来る`.
The generic ichidan fallback is suppressed for the irregular `しよう` and
`こよう` stems, so it does not propose `しる` or `こる` (including in
compounds). These are bounded lookup candidates; dictionary presence remains
the final check.
Common intention clauses with a verb volitional followed by `と思う` now reduce
the inflected thinking auxiliary while retaining the volitional for the next
bounded pass. For example, `読もうと思っていました`,
`読もうと思います`, and the negative `読もうと思いません` can propose
`読む`; known final question particles and kana spellings such as
`読もうとおもっている` follow the same path. This matches the Japan
Foundation's documented volitional-intention pattern and negative form
([grammar resource](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00098/ja/render.do)).
These are lookup candidates, not asserted lexical forms, and still require an
exact installed dictionary entry. Their full-corpus comparison remains open.
Sentence-final `かな`, `かなあ` and `かしら` can express light doubt or a
speaker thinking aloud. Reader removes these endings only when the retained
text ends in kana, then passes that text through the existing bounded verb,
adjective or copula rules. This covers `行こうかな` → `行く`,
`食べようかな` → `食べる`, `チケット取れるかなあ` → `取る`, and
`読んでみようかしら` → `読む`; it does not reduce a na-adjective modifier
such as `静かな` to `静`. These are lookup candidates only and still require
an exact installed dictionary entry. The [Japan Foundation's Marugoto grammar
notes](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate1/intermediate1_teaching_topic.pdf#page=51)
describe `かな（あ）` as light doubt and give both potential-verb and nominal
examples; a later dialogue uses `かしら` with a volitional verb
([later dialogue](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate1/intermediate1_teaching_topic.pdf#page=97)).
Regression cases are authored but unrun; full-corpus comparison remains open.
Bounded `みたい` inference and resemblance forms now unwrap common plain,
polite, past, negative, attributive and connective endings before dictionary
lookup. For example, `降ったみたいです` → `降る`, `食べないみたいでした`
→ `食べる`, `静かみたいだ` → `静か`, and `子どもみたいでした` →
`子ども`. The rule also overlaps safely with the existing `Vてみたい`
“want to try” path: both retain the preceding clause for the same candidate
reducer. Every candidate still needs an exact installed dictionary entry.
The [Japan Foundation's Marugoto teacher guide](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate1/intermediate1_teaching_topic.pdf)
identifies `みたい` as a target form and contrasts `ない` with `ないみたい`;
the [Irodori lesson index](https://www.irodori.jpf.go.jp/pre-intermediate/pdf.html)
also lists `エアコンが壊れたみたい`. Regression cases are authored but
unrun; full-corpus comparison remains open.
Bounded `ようだ` inference and comparison forms now unwrap common plain,
polite, past, negative, question, attributive and connective endings. The
reducer handles verb predicates such as `雨が降ったようです` → `降る`,
na-adjectives such as `静かなようだ` → `静か`, and noun comparisons such as
`子どものようでした` → `子ども`. These suffix rules run after the more
specific `Vようになる` and `Vようにする` rules; results remain candidates
until an enabled dictionary confirms the exact headword. The [Japan
Foundation's Marugoto guide](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate1/intermediate1_teaching_topic.pdf)
describes `ようだ` as an inference from appearance or circumstances and notes
its more formal register relative to `みたいだ`. Regressions are authored but
unrun; the full Japanese corpus comparison remains open.
Bounded inferential `らしい` forms now unwrap common plain, polite, negative,
past and connective endings before dictionary lookup. For example,
`降ったらしいです` can propose `降る`, `読まないらしかった` can propose
`読む`, and `子どもらしい` can propose `子ども`. Common lexicalized
adjectives `素晴らしい`, `すばらしい` and `いやらしい` are excluded from
this suffix reduction. These candidates still require an exact dictionary
entry. The Japan Foundation describes `らしい` as attaching to plain forms to
present an inference from heard or observed information
([Irodori Lesson 13](https://www.irodori.jpf.go.jp/assets/data/pre-intermediate/pdf/ZZ_L13.pdf#page=28)).
Regressions are authored but unrun; full-corpus comparison remains open.
Bounded `っぽい` candidates now unwrap common i-adjective endings, including
negative, past and connective forms. Examples include `子供っぽい` → `子供`,
`食べたっぽい` → `食べる`, `食べないっぽかった` → `食べる`, and
`子供っぽくなかったです` → `子供`. These are lookup candidates, so the
enabled dictionary still has to contain the exact retained headword. The
[Japan Foundation's Marugoto guide](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate2/intermediate2_teaching_topic.pdf#page=54)
describes colloquial `っぽい` as a comparison/inference form and documents
its attachment to nouns, dictionary-form verbs, past forms and negative
forms. Regression cases are authored but unrun; full Japanese-corpus
comparison remains open.
Bounded `わけ` clauses now unwrap common positive, negative, polite, past and
question copulas before reducing the retained predicate. Verb and i-adjective
clauses can attach directly (`食べないわけではない` → `食べる`,
`高いわけじゃありませんでした` → `高い`); na-adjectives use `なわけ`
(`静かなわけではないです` → `静か`), and noun clauses can use
`というわけ` (`本というわけではない` → `本`). The [Japan Foundation's
Marugoto guide](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate2/intermediate2_teaching_topic.pdf#page=54)
describes `わけじゃない / わけではない` as a softened negative attached to
verb, i-adjective and na-adjective forms. Every result is only a lookup
candidate and requires an exact installed dictionary headword. Regression
cases are authored but unrun; full-corpus comparison remains open.
Intention clauses using `V-る / V-ない + つもり` now reduce their bounded
copula and question forms to the retained verb phrase, including
`読むつもりです`, `読まないつもりだった`, `食べないつもりですか`, and
`読むつもりはありませんでした`. The Japan Foundation documents `Vつもりだ`
as a strong intention and `Vつもりはないです` as expressing lack of intention
([grammar resource](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00032/ja/render.do)).
The candidate path leaves the retained positive or negative verb for the existing
bounded morphology and still requires an exact installed dictionary entry;
regressions are authored but unrun, and full-corpus comparison remains open.
Ability clauses using dictionary-form verbs followed by `ことができる` now
reduce through common affirmative, negative, past, polite and question forms.
The bounded rule also accepts `ことは` / `ことも`, the written form `事`, and
the common kanji spelling `出来る`; for example, `泳ぐことができます` and
`話す事が出来ますか` can propose `泳ぐ` and `話す`. Nested clauses such as
`利用することができるようになった` pass through both reductions. These
remain lookup candidates, and the installed dictionary must contain the exact
headword. The grammar's `Vことができます` ability construction is documented
by the [Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00139/ja/render.do).
Focused regression cases are authored but remain unrun; broader corpus comparison
is still open.

Speculative clauses ending in `かもしれません` or `かもしれない` now reduce
to their bounded plain-form predicate, including past and negative verbs,
i-adjectives, and noun/na-adjective predicates without `だ` (for example,
`行ったかもしれません` → `行く`, `高いかもしれない` → `高い`, and
`静かかもしれません` → `静か`). The Japan Foundation documents the
construction as `S かもしれません`, with S in plain form and `だ` omitted for
nouns and na-adjectives; it also notes that the expression is not normally
used in questions ([grammar resource](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00097/ja/render.do)).
The reduction remains bounded and dictionary-validated. Focused regressions are
authored but unrun; full Japanese-corpus comparison remains open.

Experience clauses ending in `Vたことがある` now unwrap common affirmative,
negative, polite, past and question forms, including the `ことは` / `ことも`
particles and written `事` variant. For example, `行ったことがあります`,
`読んだことがありません`, and `行った事もありますか` reduce to the
retained `行った` / `読んだ` form and then use the existing past-verb rules.
The Japan Foundation documents `Vたことがあります` as describing whether an
action has been experienced ([grammar resource](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00145/ja/render.do)).
Candidates remain bounded and require an exact installed dictionary entry.
Focused regressions are authored but unrun; full Japanese-corpus comparison
remains open.

Bounded `Vるところ`, `Vているところ`, and `Vたところ` phrases now unwrap
their temporal `ところ` construction before the existing verb rules run. The
candidate recognizes common copula and connector endings such as
`飲むところです` → `飲む`, `食べているところだから` → `食べる`,
`起きたところでした` → `起きる`, and `したところで` → `する`. It also
accepts `ところへ`, `ところを`, `ところに`, and `ところで` in connected
clauses. These transformations only add dictionary lookup candidates; they do
not change selected text or its reading anchor, and an enabled dictionary must
contain the exact resulting headword. The Japan Foundation documents the
imminent, in-progress, and just-completed forms, plus temporal particle uses of
`ところ` ([grammar resource](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00036/ja/render.do)).
Focused regression cases are authored but unrun; full Japanese-corpus
comparison remains open.

The same bounded path now recognizes recent-completion `Vたばかり` phrases,
such as `食べたばかり` → `食べる`, `買ったばかりです` → `買う`, and
`読んだばかりなので` → `読む`. It removes only the temporal construction;
the separate additive `ばかりか` pattern is intentionally left intact. The
Japan Foundation distinguishes `Vたばかり` from `Vたところ` by the speaker's
sense that little time has passed since completion ([grammar explanation](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00036/ja/render.do)).
Regression cases are authored but unrun; full Japanese-corpus comparison
remains open.

Reader also reduces the distinct `Vてばかりいる` pattern for repeated or
exclusive action. Bounded plain, negative, past, polite, connective and
question forms retain the te/de verb form before ordinary morphology; for
example, `遊んでばかりいる` can propose `遊ぶ`, and
`食べてばかりいませんでした` can propose `食べる`. This remains a lookup
candidate, so an enabled dictionary must contain the exact headword. It is
separate from recent-completion `Vたばかり` and additive `ばかりか`. The
Japan Foundation lists `Vてばかりいる` and gives an example about someone who
keeps playing ([Japanese grammar syllabus](https://www.jpf.go.jp/j/project/japanese/survey/area/country/syllabus/pdf/03sy_honyaku_1china.pdf#page=64)).
Regression cases are authored but unrun, and the complete Japanese candidate
corpus remains open.
The immediate-event construction `Vたとたん(に)` / `Vた途端(に)` now keeps
the past predicate as a candidate. For example, `立ち上がったとたんに` can
resolve to `立ち上がる`, and `家に着いた途端` to `家に着く`. It accepts only
a retained phrase ending in `た` or `だ`, then relies on the ordinary verb
rules and exact dictionary lookup. The Japan Foundation describes `とたん
(に)` as an event that happens immediately after the first event and notes the
construction can imply an unexpected second event
([grammar explanation](https://www.jpf.go.jp/j/project/japanese/teach/tsushin/grammar/200906.html)).
Regression cases are authored but unrun; full Japanese-corpus comparison
remains open.
The prompt-action construction `Vます-stem + 次第` also proposes the preceding
verb, as in `届き次第` → `届く`, `分かりしだい` → `分かる`, and
`判明し次第` → `判明する`. It requires an i-row stem before `次第 / しだい`,
with explicit `き` / `来` handling for irregular `来る`, so a noun such as
`天気次第` is not reduced as a verb. Exact dictionary lookup still filters
candidates. The Japan Foundation describes `Vます形＋次第`
as taking the next action as soon as the first is complete
([grammar explanation](https://www.jpf.go.jp/j/project/japanese/teach/tsushin/grammar/201606.html)).
The irregular verb `来る` also accepts `き次第` and `来次第` as `くる` / `来る`
candidates.
Regression cases are authored but unrun; full Japanese-corpus comparison
remains open.
The bounded result construction `Vた末(に)` / `Vたすえ(に)` keeps its past
predicate as a candidate, while `Nの末(に)` / `Nのすえ(に)` retains the noun.
For example, `考えた末に` can resolve to `考える`, and `議論の末に` to
`議論`. These rules require a past `た` / `だ` form for verbs and the explicit
`の` connector for nouns, leaving lexicalized forms such as `年末` intact.
The Japan Foundation uses `考えた末` in its Japanese-language material and
`Nの末に` in an intermediate grammar lesson
([example](https://www.jpf.go.jp/j/project/culture/archive/information/1307/07-02_6.html),
[Marugoto lesson](https://marugoto.jpf.go.jp/assets/docs/teacher/resource/intermediate2/intermediate2_teaching_topic.pdf#page=154)).
Regression cases are authored but unrun; full Japanese-corpus comparison
remains open.

Bounded `そう` predicates now unwrap common copula forms such as
`読むそうです`, `読んだそうです`, `読まないそうです`, and
`読むそうでしたか`, then pass the retained verb phrase through the existing
Japanese morphology rules. Appearance forms such as `高そうです` can propose
`高い`, while `降りそうな` can propose `降る`. The rules cover common plain,
polite, past, negative, modifier and question forms; they do not attempt to
interpret arbitrary clauses. The Japan Foundation distinguishes appearance
`そう` from hearsay `そうです` and documents hearsay as following a plain form
([grammar explanation, pp. 33–34](https://www.kyozai.jpf.go.jp/kyozai/classroom/learn/explanation_answer.pdf#page=33)).
Candidates still require an exact entry in an enabled dictionary. Focused
regressions are authored but unrun, and full-corpus comparison remains open.

Bounded expectation clauses ending in `はず` now unwrap common copula,
negative, past, question, noun (`のはず`) and na-adjective (`なはず`) forms.
Strong inference clauses ending in `に違いない` / `にちがいない`, the formal
`に相違ない` / `にそういない`, and `に決まっている` / `にきまっている`
variants retain the preceding predicate through common polite, negative, past
and connective endings. For example,
`読まないはずでした` can propose `読む`, `静かなはずですか` can propose
`静か`, and `雨が降ったに違いありません` can propose `降る`. These remain
bounded lookup candidates; an installed dictionary must contain the resulting
headword. Focused regressions are authored but unrun, and full-corpus comparison
remains open.

Common impossibility clauses ending in `わけがない` / `わけもない` and
constraint clauses ending in `わけにはいかない` / `わけにもいかない` now
retain the preceding predicate through bounded polite, negative and past
forms. For example, `読んだわけがなかった` can propose `読む`, and
`食べないわけにはいかない` can propose `食べる`. The normal morphology
pass handles the retained form, and an enabled dictionary remains the final
validator. These authored regressions remain unrun pending the implementation
pass completion.

Purpose clauses such as `読みに行く` and `見に来る` now strip a bounded set of
inflected movement-verb endings and pass the retained action stem through the
existing i-row and irregular-verb rules. This covers polite, negative, past,
conditional, volitional and selected progressive forms without changing the
selected phrase. For example, `読みに行きました` can propose `読む`,
`見に来ました` can propose `見る`, and `勉強しに来ます` can propose
`勉強する`. Each remains a dictionary-validated candidate; regressions are
authored but unrun.

Te-form movement auxiliaries `Vていく` and `Vてくる` now unwrap common kana and
kanji spellings through polite, negative, conditional, past and connective
forms before the retained te/de form reaches ordinary verb morphology. This
covers changes that develop over time (`減っていく` → `減る`,
`変わってきました` → `変わる`) and action-then-movement phrases such as
`食べて行きます` → `食べる` and `読んで来た` → `読む`. Common contractions
`読んでく` and `読んでった` are included. The Japan Foundation's
[BTS00084 grammar note](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00084/ja/render.do)
describes these aspectual forms and identifies `持っていく／くる` and
`連れていく／くる` as lexicalized compounds; the auxiliary reducer preserves
those compounds for literal lookup. These remain bounded candidates that
require an exact installed dictionary entry. Regression cases are authored
but unrun; full Japanese-corpus comparison remains open.

Common inflections of contracted `Vてしまう` and `Vでしまう` now return the
retained te/de form before normal verb deconjugation. This includes polite
forms (`食べちゃいました`), polite negatives (`読んじゃいませんでした`),
negative forms (`買っちゃわなかった`), and contracted ongoing forms
(`書いちゃっています`, `読んじゃっていない`). The same bounded mapping
covers `ちゃって`/`じゃって` plus common `いる` inflections. Candidates still
require an exact dictionary headword; the selected phrase and passage are
unchanged. Regression cases are authored but unrun, and the full Japanese
candidate corpus comparison remains open.

Common decision and rule constructions now unwrap `Vことにする` and
`Vことになる` auxiliaries before looking up the preceding dictionary or
negative verb. For example, `手伝うことにしました` can propose `手伝う`,
`調べることにします` can propose `調べる`, and
`しないことになっています` can propose `する`. The Japan Foundation
documents the decision construction with dictionary and negative verb forms
and the result/rule construction with `ことになっています`
([decision](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00091/ja/render.do),
[result and rules](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00092/ja/render.do)).
The reductions remain bounded candidates and require an exact dictionary
entry; full-corpus comparison remains open.
Effort/habit clauses ending in `Vようにする` and change clauses ending in
`Vようになる` now unwrap their common progressive, past, polite, and negative
forms too. This preserves dictionary verbs, negative verbs, and potential
forms for the existing reducer; for example, `話せるようになりました`
can propose `話す`, while `話さないようにしています` can propose `話す`.
These constructions and their verb forms are documented by the
[Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00105/ja/render.do),
which also lists the change construction and potential verb input
([change](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00086/ja/render.do),
[potential forms](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00063/ja/render.do)).
Dictionary presence remains the final check; full-corpus comparison is open.
Common godan causative and causative-passive forms now add bounded candidates:
`書かせる` → `書く`, `泳がせた` → `泳ぐ`, `書かせられる` → `書く`,
`読まされました` → `読む`, and `話させられました` → `話す`. A bounded
auxiliary normalization step handles polite, negative and past endings around
these voice forms before recursion. `させられる` retains the plausible `る`,
`す` and `する` headwords as candidates; the installed dictionary must confirm
which lexical entries exist. Regression cases are authored but have not yet
been run.
Irregular candidates also include `よかった` → `いい` / `よい`,
`かっこよくない` → `かっこいい` / `かっこよい`, and `信じた` →
`信じる` / `信ずる`. Common `ずる` forms include polite, negative, potential,
causative, `なさい`, and `すぎる` variants; older dictionaries can also match
inflections of `為る`. The bounded negative-form rules cover common `ぬ` / `ん`
endings, and literary or dialectal `うた` / `うて` forms such as `問うた` →
`問う`.
These rules are independently authored: KOReader's bundled Yomichan table is
GPL-3.0-or-later, while this repository uses PolyForm Noncommercial, so that
table is not included. This expanded candidate is not yet behavior-verified.

KOReader's Japanese plugin documents that its deinflection rules come from
Yomichan's data, copied verbatim and licensed GPL-3.0-or-later. Reader uses
independently authored productive morphology and does not bundle that rule
table. Wider irregular, archaic, dialectal and lexicalized forms remain open;
this candidate has not yet had integrated or device verification. [KOReader
Japanese plugin source and data notice](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/japanese.koplugin/README.md)

The Japan Foundation's `とともに` construction now adds bounded candidates
for the preceding noun or dictionary-form verb, and removes `である` from
copular predicates. Examples include `時代とともに` → `時代`,
`卒業するとともに` → `卒業する`, and `母親であるとともに` → `母親`.
The `と共に` spelling is included. The related `と同時に` ending also keeps
the preceding noun, dictionary-form verb or copular predicate, such as
`始まると同時に` → `始まる`. These candidates can help with concurrent
events and related changes, but an exact entry in an enabled dictionary is
still required; regression cases are authored and the full candidate-corpus
comparison remains open ([Japan Foundation BMA00073](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00073/ja/render.do)).

Bounded noun-phrase candidates also cover the Japan Foundation's role
`として / としては / としても / としての`, viewpoint
`にとって / にとっては / にとっての`, topic `について / については /
についての / についても`, relation `に関して / に関しては / に関する`,
target `に対して / に対し / に対しては / に対する`, comparison
`に比べて / に比べ / と比べて / と比べ`, and contrast `と違って / と違い`
constructions. Documented polite and formal variants include `にとりまして`,
`にとり`, and `につきまして`. For example, `大学生にとっては` can propose
`大学生`, `学生としては` can propose `学生`, `試験について` can propose
`試験`, `去年に比べて` can propose `去年`, and `常識と違って` can propose
`常識`. An enabled dictionary must still contain the exact noun; regression
cases are authored, and complete candidate-corpus comparison remains open
([Japan Foundation BMA00002](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00002/ja/render.do),
[BMA00004](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00004/ja/render.do),
[BMA00007](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00007/ja/render.do),
[BMA00014](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00014/ja/render.do),
[BMA00026](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00026/ja/render.do),
[BMA00028](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00028/ja/render.do),
[BMA00060](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00060/ja/render.do)).

Comparative `Nより / Nよりも / Nよりは` forms now retain the preceding noun
phrase as a lookup candidate, including one-character nouns; for example,
`今年の夏より` → `今年の夏` and `今よりも` → `今`. This extends the existing
`に比べて / と比べ` reducers. Literal phrase lookup remains available, and an
exact entry in an enabled dictionary is still required. The Japan Foundation
documents this comparison in [BTS00102](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00102/ja/render.do).

Approximate quantity and time forms `Nぐらい / Nくらい / Nごろ` and extent
forms `Nほど / N程` now retain the preceding phrase before common particles
and copular endings, including `6時ごろに` → `6時`, `1980年ごろから` →
`1980年`, `8時間ぐらい` → `8時間`, and `彼ほどではない` → `彼`. Literal phrase
lookup remains available; exact dictionary entries still determine whether a
candidate is shown. The Japan
Foundation documents `ぐらい / ごろ` in [BTS00019](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00019/ja/render.do)
and lists `ほど / ほどの` in its [grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do).

The noun-candidate set now also includes documented place/field/time `において`,
cause/method/source `によって`, mediation/duration `を通じて / を通して`,
dispute `をめぐって / をめぐる`, representative examples `をはじめ`, and
intended-audience `向け` endings. For instance, `地震によって` can propose
`地震`, `日本において` can propose `日本`, and `インターネットを通じて`
can propose `インターネット`. These are bounded lookup candidates; dictionary
presence remains required and corpus coverage is unverified ([Japan Foundation
BMA00027](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00027/ja/render.do),
[BMA00047](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00047/ja/render.do),
[BMA00049](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00049/ja/render.do),
[BMA00050](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00050/ja/render.do),
[BMA00052](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00052/ja/render.do),
[BMA00055](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00055/ja/render.do)).

Scope and range phrases also retain bounded noun candidates for `に限って`,
`に限り`, `に限らず`, `にかかわらず / にかかわりなく`,
`にもかかわらず`, and `は問わず / を問わず`. Examples include
`年齢に限らず` → `年齢`, `雨にもかかわらず` → `雨`, and
`国籍を問わず` → `国籍`. These reductions preserve the selected text and
still require an exact enabled-dictionary entry. The generic `限り` reducer
also avoids retaining the case particle in forms such as `お客様に限り`.
Regression cases are authored; full corpus comparison remains open ([Japan Foundation BMA00013](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00013/ja/render.do),
[BMA00023](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00023/ja/render.do),
[BMA00059](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00059/ja/render.do)).
Exception phrases `Nを除いて / Nを除き / Nを除けば`, with bounded `Nを除く`
attributive forms, also retain the preceding noun phrase. Thus
`日曜日を除いて` → `日曜日`, `私を除いては` → `私`, and
`飛行機代を除けば` → `飛行機代`. The longer `除いては / 除いても`
forms do not leave `は / も` attached to the candidate. This is an
independently authored lookup proposal; the selected passage remains intact,
and an exact installed-dictionary entry is still required. Focused regression
cases are authored but unrun; corpus comparison remains open ([Bunpro grammar
reference](https://bunpro.jp/ja/grammar_points/552), [Nihongo Kyoshi examples](https://nihongokyoshi-net.com/2020/03/10/jlptn2-grammar-nozoite/)).

The Japan Foundation's `上で` constructions now preserve dictionary candidates
from `Nの上で`, `V(dictionary form)上で`, `Vた上で`, and action-noun
`Nの上で` phrases. Bounded continuations include `上では`, `上でも`, and
`上での`; only the explicit noun connector `の` is removed. Examples include
`利用する上で` → `利用する`, `考えた上で` → `考える`, and
`地図の上では` → `地図`. These are lookup candidates, not source-text edits;
exact dictionary validation and the full corpus comparison remain open
([Japan Foundation BMA00061](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00061/ja/render.do)).

The Japan Foundation also lists `際 / 際に / 際は` as a temporal construction.
Reader now keeps a bounded candidate from dictionary-form and past verbs, or
from an explicit `Nの` connector, including `際には`. For example,
`申し込む際に` → `申し込む`, `訪問した際は` → `訪問する`, and
`帰国の際には` → `帰国`. Demonstrative expressions such as `この際` remain
literal instead of being split into a false one-character candidate. These
are lookup candidates only and must still match an enabled dictionary entry;
the full candidate corpus has not yet been compared. The pattern appears in the
[Japan Foundation grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do),
with `Nの際` in its [B2 lesson material](https://www.kyozai.jpf.go.jp/kyozai/material/JLP00006/JFS_Lesson_plan_B2_3.pdf#page=3)
and `Vた際` in its [grammar examples](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00003/08grammar.pdf#page=4).

Formal occasion phrases also keep candidates after `N/V(dictionary form) +
に際して / に際し` and `N/V(dictionary form) + にあたって / にあたり`,
including common polite and topic-marked forms. For example,
`卒業に際して` → `卒業`, `出発するに際し` → `出発する`,
`開会に際しまして` → `開会`, `契約に際しては` → `契約`,
`入学にあたって` → `入学`, and `留学するにあたり` → `留学する`.
These are bounded lookup candidates; the selection remains unchanged and an
enabled dictionary must contain the proposed headword. The Japan Foundation
inventory lists the related `際 / 際に / 際は` construction; Japanese teaching
references document the `N/V(dictionary form)` attachments for both forms
([grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do),
[に際して](https://nihongokyoin-planet.com/oshiekata/bunkei/ni-sai-shite),
[にあたって](https://nihongokyoin-planet.com/oshiekata/chukyu-kara-manabu/20)).

Repeated-event phrases now keep bounded candidates after `V(dictionary form) +
たびに / 度に` and `Nの + たびに / 度に`, including the topic-marked `には`
form. For example, `見るたびに` → `見る`, `旅行のたびには` → `旅行`, and
`帰国の度に` → `帰国`. Demonstratives such as `そのたびに` and `この度に`
remain literal instead of producing a one-character false candidate. The
selected text is unchanged, dictionary lookup validates every candidate, and
the complete morphology corpus comparison remains open ([MIT Tobira grammar
lesson](https://live.ocw.mit.edu/courses/21g-s56-japanese-vi-spring-2023/mit21g_s56_grammar_lesson08.pdf#page=35),
[teaching examples](https://nihongokyoin-planet.com/oshiekata/dekiru-3/08)).

Additive `だけでなく…も` and `ばかりか / ばかりでなく` clauses now retain
bounded lookup candidates from plain predicates, nouns, `ANな`, and `N/ANである`
forms. For `だけ`, the documented `に / で / から` particle placements before
or after `だけ` can also yield the lexical noun candidate. Examples include
`勉強するだけでなく` → `勉強する`, `静かなだけではなく` → `静か`,
`子どもにだけでなく` / `子どもだけにでなく` → `子ども`,
`学生であるばかりか` → `学生`, and `食べたばかりでなく` → `食べる`.
The additive `ばかりか` rule is separate from the recent-completion `Vたばかり`
rule; an enabled dictionary still decides whether each exact candidate exists.
The Japan Foundation documents these forms and attachments in
[BMA00003](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00003/ja/render.do)
and [BMA00070](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00070/ja/render.do).

Contrastive `反面 / 半面` phrases now retain bounded candidates from visible
predicate connectors, including dictionary-form or past verbs, i-adjectives,
`ANな`, `Nの`, and `N/ANである`. For example, `便利になった反面` can reach
`なる`, `便利な反面` yields `便利`, and `学生である反面` yields `学生`.
The demonstrative discourse transition `その反面` and other demonstrative
phrases are left intact. The Japan Foundation lists the pattern and gives
`豊かで便利になった反面` in its reading material.

The noun-attached `Nは別として` and documented predicate `Vかどうかは別として`
constructions now retain the preceding phrase for exact dictionary lookup.
For example, `給料は別として` yields `給料`, and
`実現できるかどうかは別として` yields `実現できる`. These are lookup
candidates only; the full Japanese corpus comparison remains open. The examples
appear in the Japan Foundation's [DCH00010](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00010/ja/render.do)
and [DCH00005](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00005/ja/render.do)
materials.

`といっても / とはいえ` now unwraps plain noun, adjective and verb phrases,
including documented noun/na-adjective copula forms. `Nをうけて / Nを受けて`
retains its preceding noun phrase. Examples include `日本語教育といっても` →
`日本語教育`, `小学生とはいえ` → `小学生`, and `犯罪の増加を受けて` →
`犯罪の増加`. Exact enabled-dictionary lookup remains authoritative; full-corpus
comparison is still open. Japan Foundation references: [BMA00020](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00020/ja/render.do),
[BMA00053](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00053/ja/render.do),
and [DCH00004 grammar exercises](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00004/07grammar.pdf#page=2).

For ongoing change, the existing `Vます-stem + つつある` reducer now covers
additional connective/negative forms and `する` stems;
examples include `減りつつある` → `減る` and `勉強しつつありました` →
`勉強する`. Predicate-attached `ものだ / ものではない` also unwraps common
plain, past and negative forms, including `教えたものだ` → `教える` and
`旅行するものではない` → `旅行する`. The rule requires a visible predicate
ending and leaves possessive `Nのものだ` phrases intact. These patterns appear
in the Japan Foundation's [DCH00004](https://www.kyozai.jpf.go.jp/kyozai/material/DCH00004/ja/render.do)
and [BMA00021](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00021/ja/render.do)
materials. Candidate-corpus comparison remains open.

The fixed `言うまでもない / 言うまでもなく` expression now offers `言う`
as a bounded dictionary candidate (and preserves `いう` for kana spellings),
without trying to tokenize any preceding sentence. The Japan Foundation lists
the expression in its grammar inventory and uses `ことは言うまでもない` in
its reading material. Literal lookup remains available.

Focus and topic particles now also preserve bounded candidates: `N(+particle)こそ`,
`Vてこそ`, `…からこそ / …ばこそ`, and topic-setting `というと / といえば /
といったら`. For a selection containing a complete `NしかVません` construction,
Reader keeps candidates for the noun phrase and the negative predicate so normal
verb morphology can continue. Examples include `今度こそは` → `今度`,
`あなたにこそ` → `あなた`, `春といえば` → `春`, and
`田中さんしか来ませんでした` → `田中さん` / `来る`. These are lookup
candidates only and still require an enabled-dictionary match. Japan Foundation
sources: [BMA00062](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00062/ja/render.do),
[BTS00122](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00122/ja/render.do),
and the [grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do).

The `こそ` reducer also finds the focused phrase inside a longer selection,
including `彼こそ日本を代表する作家です` → `彼`,
`あなたにこそこの本を読んでほしい` → `あなた`, and
`見てこそ、そのすばらしさがわかる` → `見る`. It retains bounded
`からこそ` and `であればこそ` clauses for the existing verb/copula reducers,
while guarding the lexical substring in `起こそう`. The selected passage
remains intact; these additional regressions are authored but unrun.

The `さえ` reducer now keeps the focused noun when a selection continues past
the conditional into its result clause, and when a case particle such as `に`
or `へ` precedes `さえ` in a longer sentence. For example,
`あなたさえ一緒にいてくれれば、何も怖くはありません` still proposes
`あなた`, `人さえいれば何も怖くない` proposes `人`, and
`彼にさえ相談しなかった` proposes `彼`. Candidate extraction
stays bounded to a nearby conditional ending and the enabled dictionary must
confirm the headword. A one-character prefix must have a clear conditional
predicate, and lexical continuations such as `押さえれば`, `押さえこめば`,
and `押さえられれば` are excluded even in longer selections. Common kana nouns
such as `こと`, `ひと`, `もと`, and `あと` are preserved when their final `と`
resembles a case particle. The original selection is unchanged. Regressions
are authored but unrun; the rule follows the noun-plus-particle `さえ` construction
documented by the [Japan Foundation](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00040/ja/render.do).

Additional clause candidates now cover the Japan Foundation's `というより`
reformulation, `せいだ / せいで / せいか` causal constructions (including
`せいにする`), and negative clauses headed by `決して`, `必ずしも`, or
`あまり / あんまり`.
Examples include `学生というよりむしろ` → `学生`, `部下のせいにした` →
`部下`, `決して忘れません` → `忘れる`, `必ずしも高くない` → `高い`, and
`あまり広くありません` → `広い`.
The original text remains unchanged; exact entries in an enabled dictionary
remain required. These bounded candidates are based on the Japan Foundation's
[grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do),
[BMA00019](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00019/ja/render.do),
[BMA00015](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00015/ja/render.do),
[BMA00066](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00066/ja/render.do),
and [BTS00155](https://www.kyozai.jpf.go.jp/kyozai/material/BTS00155/ja/render.do).
Candidate-corpus comparison remains open.

Japan Foundation `さえ / でさえ / さえ…ば` candidates now retain noun phrases
before the focus particle, including case-particle forms such as
`大学にさえ入れれば` → `大学`, `暇さえあれば` → `暇`, and
`クラシック音楽さえ聞いていれば` → `クラシック音楽`. The `Vます-stem
さえすれば` construction uses the existing bounded verb-row mappings;
potential e-row forms also retain the underlying godan candidate
(`入れさえすれば` → `入る` / `入れる`). Inserted `さえ` after a te/de form is
removed before the normal auxiliary reducers run (`返してさえくれれば` →
`返す`). These remain candidates: exact
headword lookup in an enabled dictionary is required, and the selected passage
is unchanged. Focused regressions are authored but unrun; the full candidate
corpus remains open ([Japan Foundation BMA00040](https://www.kyozai.jpf.go.jp/kyozai/material/BMA00040/ja/render.do),
[grammar inventory](https://www.kyozai.jpf.go.jp/kyozai/grammar/text/kanalist/ja/render.do)).

![Looking up carried in the Harbour Dictionary](screenshots/dictionary-word-form.png)

In Dictionaries, **Word forms by default** sets how Reader handles inflections. **Fuzzy search by default** controls the extra spelling scan after a miss. Both are on for a fresh installation. Each book or PDF can use its own choice for either setting. **Use the default fuzzy search setting** returns that edition to the library preference. On upgrade, any existing Word forms choice supplies the initial fuzzy choice at the same scope. Each setting can then be changed separately.

![Dictionary settings with Word forms on and a book-specific fuzzy choice](screenshots/dictionary-fuzzy-settings.png)

## Japanese incidental-action phrases

Word forms now retain a bounded lookup candidate before `ついでに` and its
less common spelling `序でに`. The supported attachments are dictionary-form
verbs, past-form verbs and `Nの` phrases: `散歩するついでに` can propose
`散歩する`, `行ったついでに` can propose `行く`, and
`買い物のついでに` can propose `買い物`. Forms with `は`, `も` or `の`
after the construction are also unwrapped. Demonstratives such as
`そのついでに` stay literal. These are candidates only; an enabled dictionary
must contain the exact headword. The original selection is unchanged.
Regression cases are authored but have not been run, and full-corpus
comparison remains open. The attachment patterns are described in this
[Japanese grammar lesson](https://nihongokyoin-planet.com/oshiekata/manabou-4/28).

The lookup also unwraps `Vないでいる`, which describes continuing not to do
something. It keeps the full negative verb so the existing conjugation rules
can recover its dictionary form: `読まないでいる` can propose `読む`, and
`食べないでいました` can propose `食べる`. Common polite, past, question and
connective forms are covered. A `ない` ending is required, preventing the rule
from stripping a copula or adjective. The candidate is still filtered by exact
headword lookup in an enabled dictionary. Regressions are authored but unrun;
the complete corpus comparison remains open. KOReader's pinned
[Japanese deinflection reference](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/japanese.koplugin/yomichan-deinflect.json)
includes this progressive/perfect form; Reader's rule is independently authored.

The lookup also handles the common ら抜き potential form of irregular `来る`
in kana, simplified kanji and traditional kanji spellings. For example,
`これる`, `来れない`, and `來れれば` can propose `くる`, `来る`, and `來る`;
compound text such as `持って来れた` can propose `持って来る`. Bounded
negative, past, te, conditional, polite and question forms are included. Every
candidate still requires an exact headword in an enabled dictionary. Regression
cases are authored but unrun, and complete corpus comparison remains open.
KOReader's pinned [Japanese deinflection reference](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/plugins/japanese.koplugin/yomichan-deinflect.json)
includes the base potential mappings; Reader's forms are independently authored.

## Fuzzy retry after a miss

With fuzzy search disabled, an ordinary miss in an enabled dictionary opens a
prefilled editor. Edit the word if needed and choose **Fuzzy search** for this
lookup. The original passage remains selected, and the book and library
preferences retain their saved values. Cancel returns to the passage or the
typed lookup editor. If the retry finds nothing, the result can be dismissed
without another prompt. [Pinned miss and retry callbacks](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerdictionary.lua#L1465-L1504)

The Mac tests exercise the visible landscape keyboard, an edited query from
an EPUB selection, and cancelling or exhausting a retry from typed lookup.
The definition close returns to the original selection and reading position.
[Simulator capture](screenshots/landscape-dictionary-fuzzy-retry.png) · [Pinned callback check](../scripts/compare-dictionary-fuzzy-retry.py)

## Reference behavior

Pinned KOReader exposes a global fuzzy default and saves a separate option for each edition. Its lookup picker passes `--exact-search` to sdcv when fuzzy is off. With fuzzy enabled, sdcv can try case and English suffix forms and then edit distance. KOReader's language-support plugins can still supply form candidates when fuzzy is off. Reader handles word forms in its own lookup and applies Fuzzy search only to the bounded spelling scan. Both skip edit-distance suggestions for CJK selection. [KOReader setting and dispatch](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerdictionary.lua#L327-L351) · [KOReader candidates](https://github.com/koreader/koreader/blob/9192014d8bd82a91dc1012473be0f238dedfdb54/frontend/apps/reader/modules/readerdictionary.lua#L1341-L1377) · [sdcv word lookup](https://github.com/Dushistov/sdcv/blob/v0.5.5/src/stardict_lib.cpp#L1261-L1355) · [Japanese and Chinese selection](cjk-dictionary-selection.md)

The local comparison exercised the pinned Lua menu callbacks and lookup dispatch. The Reader simulation used an authored EPUB and PDF to verify edition switching, disabling fuzzy while preserving inflections, exact and CJK lookups, restoration of both policies after reopening, and return to the original reading location. The migration test loads the earlier paired settings and changes each policy independently.

The Reader implementation ranks the candidate spellings while streaming each selected index and keeps the senses for the best available spelling within its existing result and byte limits. Tests cover direct entries, aliases, distinct results across dictionaries, casing, per-book persistence, selecting a word through the reading UI, and returning to that passage.

## Original EPUBs on the Oasis

An independent scan of the four installed StarDict dictionaries found 64 inflected word candidates in eight original EPUBs. For 55 selections, installed sdcv found no exact entry and returned the independently identified roots in ordinary lookup. These covered eight suffix families. On both the Mac and Oasis, Reader opened each original chapter, selected the word with a long press and displayed the same dictionary, headword and visible definition for all 77 results. Closing every popup restored the passage and its selection. The original EPUBs, dictionary files, saved Reader data and Browser session retained their checksums.

The median physical lookup was 0.94 seconds with other device checks running. The observed range was 0.87–9.97 seconds. The comparison covers the 55 word-form cases. The following comparison covers the remaining suggestions.

## Similar spellings

Reader compares Unicode characters and allows an adjacent transposition, an insertion, a deletion or a substitution. It uses sdcv’s cutoff of fewer than three edits and gives closer spellings priority. Each suggestion can open definitions from multiple enabled dictionaries. CJK selections use literal lookup and supported Japanese forms; they do not use edit-distance spelling suggestions. Closing the popup or putting the Kindle to sleep cancels its background search. [sdcv suggestion ranking](https://github.com/Dushistov/sdcv/blob/v0.5.5/src/stardict_lib.cpp#L1269-L1355) · [KOReader dictionary lookup](https://github.com/koreader/koreader/blob/v2026.07.1/frontend/apps/reader/modules/readerdictionary.lua)

![Reader suggesting a headword after two adjacent letters were transposed](screenshots/dictionary-spelling.png)

Nine further long presses in five original EPUBs exercised suggestions across four installed dictionaries. Reader on the Mac and the Oasis returned all 82 distinct definitions found by installed sdcv. Each result was checked by dictionary, headword and a digest of the full visible definition. Closing every popup restored the selected passage.

One selection also displayed a direct headword that sdcv missed. An independent scan found its index record and verified its definition bytes in the compressed dictionary. The index had 108 entries out of sort order relative to their neighbors. For this headword, sdcv’s binary search selected index page 2, while the valid entry was on page 49. Reader’s sequential scan recovered it. [sdcv index search](https://github.com/Dushistov/sdcv/blob/v0.5.5/src/stardict_lib.cpp#L687-L745)

On the Oasis, the median time to the final suggestions was 3.25 seconds across these nine selections. The range was 0.90–18.35 seconds. The popup remained dismissible while suggestions were loading. The source documents, dictionaries and saved reading and Browser data retained their checksums.

## Godan passive and causative voice

Common passive, causative, and causative-passive godan forms now propose their lexical a-row verb through polite, negative, past, conditional, and connective endings. Bounded te-form auxiliaries also compose with these voice forms, including passive progressive and completion phrases. Examples include `書かれた` → `書く`, `泳がれなくて` → `泳ぐ`, `話させました` → `話す`, `書かせられた` → `書く`, `読まされた` → `読む`, and `読まれてしまった` → `読む`. These are lookup candidates, not grammatical assertions: an enabled dictionary must contain the exact headword, and the selected passage and reading anchor remain unchanged. The focused Kindle-feature Mac-simulator Japanese morphology group passes 12/12, and the dedicated `godan_voice_forms_reduce_through_finite_and_te_form_auxiliaries` regression passes 1/1; the complete KOReader morphology corpus and false-positive rate remain unverified.

## Candidate boundaries and contextual lookup

Japanese advice questions now reduce both unvoiced and voiced past-conditionals, so `泳いだらいかがですか` can reach `泳ぐ`. `Nに伴って / Nに伴い` now retains the complete noun phrase before the connector, including `人口増加にともない` → `人口増加`; `Nにもかかわらず / Nにかかわらず` also permits a one-character noun such as `雨`. Fixed irregular `来次第` and `來次第` forms reach their matching dictionary headwords.

The reducer keeps Japanese selection context intact while suppressing known false roots. Lexicalized movement phrases such as `持ってきた` can retain the compound headword `持ってくる` without reducing it again to `持つ`; `連れてきた` does not invent `連れる` from the motion compound. Standalone `いただく` and the isolated particle phrase `を除いて` stay literal, while their actual dictionary entries remain available through exact lookup. Narrow guards also prevent `しげ` from inventing `しい` and `っせえ` from producing an unattested verb candidate.

The focused Kindle-feature Mac-simulator checks pass: Japanese morphology 12/12, CJK prefix selection 5/5, and Reader CJK interaction 5/5 (one external-publication test is ignored without its cached book and font). The Reader fixture verifies automatic Japanese text selection, dictionary lookup, and returning to the original passage, including the newly covered `やがる` path. The full KOReader/Yomichan corpus, false-positive rate across real dictionaries, and real-book comparison remain open; Yomichan GPL rule data is not copied.

## Compared with KOReader's deinflector (2026-12-18)

KOReader's Japanese deinflector (`plugins/japanese.koplugin/deinflector.lua` at 9192014d) was run headless on
its own built runtime and compared with Reader's candidates in two ways.

- **Conjugation table** (committed, `tests/fixtures/japanese-word-forms/conjugations.tsv`): 945 forms written
  from standard conjugation tables for ichidan, godan, suru and kuru verbs and i-adjectives (polite,
  negative, past, te, conditional, volitional, imperative, passive, causative, potential, desiderative and
  common te-auxiliaries). KOReader offers the dictionary form for 805. Reader offers it for all 805 and for
  128 of the 140 KOReader misses (such as `〜ないで`, `〜ておく`, `〜ながら`, `〜やすい`, `〜くなる`).
  `japanese_word_forms_cover_every_conjugation_koreader_deinflects` holds this.
- **KOReader's whole rule table**: every one of its 569 rule variants run forwards from real dictionary
  forms, one and two rules deep (5,993 forms; KOReader finds every one). Reader finds every form except
  those listed as decided in the test (`decided_exclusion`): strings the suffix table builds that are not
  Japanese (`書っちゃう`, `せさせる`, `信じされる`, a progressive of the adjective `ない`), lone colloquial
  endings (`ねえ`, `ええ`) and lone stems or auxiliaries with no word before them (`い`, `き`, `させ`,
  `これ`), which Reader keeps from inventing verbs. The table is derived from KOReader's GPL rule data, so it
  is not in the repo; the ignored test `japanese_word_forms_follow_koreader_rule_table` reads it from
  `JA_KOREADER_RULE_FORMS` (generator and notes in the SanDisk `perf/ja-compare/`).

Gaps closed by this comparison, each written from the grammar, not copied:

- `したい`, `したくない`, `したかった`: the desiderative uses the masu stem, so `し` gives `する` and `き`
  gives `くる`.
- A bare continuative stem (`書き` → `書く`, `食べ` → `食べる`) and the stems of compounds (`食べすぎ`,
  `書かせ`, `食べられ`, `食べちゃい`). Bounded: a kanji and one stem kana, or a known auxiliary stem, so
  `ください`, `ほしい` and lone kana stay as they were.
- The written imperative `〜よ` after a causative (`書かせよ`, `食べさせよ`), and `話せよ` (the godan
  imperative and the particle よ).
- The kana causative `こさせる` → `くる`, and the formal passive of suru verbs (`勉強せられる` → `勉強する`).
