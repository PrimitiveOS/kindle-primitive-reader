# KOReader reading feature coverage audit

**Reference:** KOReader v2026.07.1, commit `9192014d8bd82a91dc1012473be0f238dedfdb54`  
**Purpose:** prove that every in-scope reading behavior in the pinned reference is either implemented, tracked as a gap, or explicitly assigned elsewhere/out of scope.

KOReader is mature and its behavior is spread across reader modules, menus, document providers, plug-ins, settings and device-specific code. A list of visible workflows alone can miss useful behaviors. Keep a pinned-source census and a behavior-level traceability ledger, then execute the ledger through complete user workflows.

## What the existing inventory proves

On 2026-12-12, the documented static audit was run against `../build/koreader-reference-v2026.07.1/`:

```text
Matched 531 entries at 9192014d8bd82a91dc1012473be0f238dedfdb54
```

The audit checks that `docs/koreader-source-inventory.md` names every upstream identifier in the pinned reader-module, file-manager, document-module, bundled plug-in, static dispatcher-action, reflow-control, fixed-page-control and top-level menu-registration groups. The total is 324 identifiers from the first groups plus 207 static dispatcher actions. Run it with:

```sh
python3 scripts/check-koreader-inventory.py ../build/koreader-reference-v2026.07.1
```

That is a **name census**, not proof that each identifier's behaviors have been described or ported. The checker does not inspect dynamic submenus, dispatcher action implementations, setting dependencies, dialog flows, localization strings, provider-specific edge cases or rendering-engine behavior. The 774-control desktop matrix is a useful visual index, but it is partly stale and is not acceptance evidence. The [gap register](koreader-gap-register.md) remains the current behavior ledger.

The ledger currently has 121 feature rows: 47 complete or implemented in source, 61 partial, 10 closed and 3 intentional divergences. That is a truthful implementation snapshot, but source-to-behavior reconciliation remains open. We cannot claim that the feature inventory is complete until it closes.

## Coverage contract

Every reading behavior found in the pinned source must receive one of these dispositions:

| Disposition | Meaning |
| --- | --- |
| `PORT` | Reader needs a native equivalent. Map the behavior to a stable gap-register ID and one or more user workflows. |
| `PRIMITIVEOS_OWNER` | The capability belongs to Launcher or another PrimitiveOS component. Record the owner and the Reader handoff/return behavior. |
| `DEVICE_GATED` | KOReader exposes it only on hardware or input capabilities absent from the declared Kindle target. Record the source condition and target capability; revisit when targets change. |
| `OUT_OF_SCOPE` | It does not support local reading, finding, understanding, marking or managing a book. Record the reason so it is not mistaken for an undiscovered feature. |
| `UNKNOWN` | The source behavior or target relevance is not yet understood. Keep it open; do not silently omit or exclude it. |

One upstream module can map to many feature IDs, and one feature can cross modules. A grouped gap row may be marked complete only when every behavior named in that row is implemented. Split rows when their behaviors can be independently complete or have materially different status. A workflow is complete only when all linked `PORT` rows are implemented in source and no linked source behavior remains `UNKNOWN`; runtime acceptance is a separate gate.

For each `PORT` behavior, record its triggering action and eligibility condition, visible result, document/provider path, changed state, persistence/resume behavior, error or cancellation outcome, Reader source path, and a concrete comparison scenario. A source line or a checked sub-item alone is not completion evidence.

## Source surfaces and audit status

| Source surface | Census status | Behavior-level reconciliation |
| --- | --- | --- |
| Reader modules, file-manager modules, document modules, bundled plug-ins | All identifiers are checked by the 531-entry inventory script. | Open: trace each user-facing action and conditional behavior to a gap ID or a recorded disposition. Reading plug-in tasks must be implemented natively; a general plug-in runtime is excluded. |
| Reflow and fixed-page control definitions | All 58 control identifiers are checked by the inventory script. | Open: reconcile each setting's values, dependencies, defaults, persistence and per-format applicability. |
| Top-level reader menus | Registered identifiers are checked by the inventory script. | Open: include dynamic and context-sensitive submenus, disabled states, confirmation/cancel flows and action results. |
| Static dispatcher actions | All 207 identifiers are checked by the 531-entry inventory script. | Open: map each action's behavior, arguments, state changes and target capability gates to a gap ID or recorded disposition. |
| Runtime-registered and option-generated dispatcher actions | Not included in the 531-name check. | Open: enumerate actions registered by relevant plug-ins and action variants generated from option settings, then map their reading behavior or scope disposition. |
| Gesture actions | Partly named in reader modules and gesture plug-ins; action identifiers are not exhaustively checked. | Open: enumerate aliases, target capability gates, gesture assignments and their state changes. |
| Document providers and rendering engines | Provider modules are named; deep CREngine/KOPT/PDF/OCR behavior is not covered by the name check. | Open: trace reflow, fixed-page, scan/OCR, link, selection, search, zoom, annotation and resume behavior per applicable provider. |
| Dialogs, popups, lookup services, language catalogs and accessibility | Not exhaustively covered by the name check. | Open: enumerate actionable controls and user-visible states, including failure, cancellation, language fallback, focus and supported assistive behavior. |
| Platform and device-specific code | Partly represented in device-gated notes and module inventory. | Open: confirm relevant Kindle actions and assign system capabilities to Launcher; document unavailable hardware branches. |
| Archive, image, ebook, office and fixed-page formats | Format names and several adapters are in the gap register and reading parity plan. | Open: reconcile every registered format/provider behavior, including malformed input, resource limits, page order, links, selection, errors and saved location. |

## Workflow execution map

These workflows organize implementation work. They do not replace source coverage: each one must link back to all relevant gap IDs.

| Workflow | Coverage to reconcile before calling it complete |
| --- | --- |
| Open, identify and resume a book | File recognition, metadata, provider selection, unsupported/error handling, initial location, saved location, history and return to the originating library/folder. |
| Read reflowable books | Layout and pagination, scrolling, typography, styles, language and scripts, images/tables/MathML, footnotes, links, non-linear content, refresh behavior and reading-position stability. |
| Read fixed pages and scans | Fit/zoom/pan, crop/rotation/spreads, page order, text layer/OCR, scan reflow, search/selection, page marks, refresh, memory limits and view restoration. |
| Navigate a book | Contents and alternate contents, page map, page jump, skim, links, cross-book links, forward/back history, hidden flows, bookmarks and chapter/progress indicators. |
| Understand and look up passages | Selection modes, text extraction, dictionary sources and word forms, language handling, translation/Wikipedia where in scope, popups, history, offline/error behavior and return to the same passage. |
| Mark and review | Bookmark, highlight, note, edit, move/resize, colors/styles, bulk actions, exports/imports, conflict handling, persistence and cross-provider behavior. |
| Search | Literal/regex modes, normalization, scope, result ordering and limits, excerpts, next/previous navigation, cancellation, Unicode and fixed-page text-layer behavior. |
| Manage local reading data | Book details/status/rating, statistics, vocabulary, profiles, per-book/per-folder settings, backup/restore, sidecar compatibility and data recovery. |
| Read supported formats | Every format accepted by Reader, its actual parser/provider path, package resources, page/content order, supported interactions, bounded work and clear rejection of unsupported variants. |
| Use Reader controls accessibly | Menus/toolbars, gestures, physical page buttons, dialogs/popups, language catalogs, RTL, focus/pressed states, legibility and applicable assistive behavior. |

## Remaining audit work

- [x] Reconcile the named source identifiers in the supported module, control, plug-in, static dispatcher-action and top-menu groups against the pinned Git tree (531 entries, including 207 static actions).
- [ ] Build the behavior-level crosswalk from every in-scope source action, setting, submenu, provider path and reading plug-in task to gap-register IDs or explicit scope dispositions.
- [ ] Review every `UNKNOWN` and every grouped gap row; split rows where independent behaviors could otherwise be hidden by one status.
- [ ] Confirm all format and device conditions, including error/cancel/resume paths, have an owner and a workflow mapping.
- [ ] Re-run the named-identifier check when the pinned reference or source inventory changes; perform feature comparisons only in Phase 7, after implementation closes.

## Delivery rule

Keep implementing known gaps while the source-to-behavior crosswalk is built; the audit must not stop implementation. Choose a connected user journey and implement its Reader UI/action, provider behavior, state persistence and return path together. Update the owning gap rows and plan after that slice. This shortens the feedback loop without shrinking the reading scope or hiding useful KOReader behavior.
