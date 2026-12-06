# Shared Wikimedia content

The landmark and peak content: the compact facts that the prepared source [`wiki`](#the-wiki-source)
holds, and how the compilers read them. The compiled device formats in [obc-data](obc-data-products.md#device) and
[OBCM](obcm-map.md) are separate outputs.

- Writers: the producer of `wiki` (`host/obc-data-steps/src/wiki.rs`) with the steps of `tools/wiki`
  (`facts.py` holds the compact fact format).
- Readers: the landmark and peak compilers (`host/obc-pack/src/landmarks/`), the device cell steps.
- Related: [obc-data `wiki`](obc-data-producers.md#wiki), [OBCM](obcm-map.md), [planner
  release](planner-release.md).

## Policy owners

`host/obc-pack/src/landmarks/policy.json` owns the category roots and exclusions. `policy.rs` owns
the precedence of the sixteen categories. The policy excludes glaciers.
Ordinary OSM service-place filters remain separate. Peak content does not need a landmark
category.

`specs/content-languages.json` owns supported languages and order: English, German, French, Spanish.
`locale.rs` selects a usable local language through P131/P37, then P17/P37, then that order.
Administrative traversal has depth eight and at most 64 entities. These dependencies are pinned
source inputs.

The landmark module owns article, name, photo and credit eligibility. Both collection compilers use
it. Acquisition records facts and API outcomes; compilation applies these rules. A policy edit
recompiles retained facts. Only a missing fact requires acquisition. There is no separate
acquisition rule language.

## Identity and source pins

A subject id is the resolved Wikidata QID. An exact Wikipedia link without a Wikidata item uses
`wiki-<language>-<pageid>`, as the peak compiler does. The canonical language follows
supported-language order over confirmed language links. Titles and coordinates are not stable ids.
Acquisition retains the sitelink, redirect or language-link evidence from the dumps that resolves an
input link. It does not infer identity from a name, proximity, filename or camera position.

A pin contains source identity, source revision and SHA-256 of retained bytes:

| Source | Identity | Revision |
| --- | --- | --- |
| Entity, class or locale | canonical QID | Wikidata `lastrevid` |
| Article | wiki and page id | Wikipedia revision id |
| Commons metadata | Commons page id | description-page revision id |
| Image bytes | Commons file identity | file timestamp and upstream SHA-1 |

An image retains its canonical filename and source URL as well as its identity. The producer
reuses a retained file with the same Commons identity and file revision. A confirmed missing fact
carries its requested key and the evidence of absence from the dump or Commons response. It has no revision.

A region, OSM extract, transport implementation or image transform is not part of a source pin.
The prepared version manifest pins the input dumps and output shards. The same fact can serve
more than one region and collection.

## Retained inputs and Store boundary

The acquired record keeps only fields needed for compilation and provenance: subject id; supported
labels; coordinates; relevant claims and sitelinks; class and locale dependency pins; exact link
proofs; and per-asset outcomes. Each article retains language, canonical title, page id, revision
id, revision source URL, compact lead HTML, licence and required original notices. The producer
reads the Wikipedia Enterprise HTML dump. The rendered HTML must identify the page in the record
and supplies the revision of the retained lead.

Each image candidate retains its source claim or eligible article identity, Commons identity,
metadata/file pins, thumbnail URL, dimensions, relevant subject metadata and required licence/credit
fields. Device conversion uses the standard 500 px thumbnail. Commons names it in `thumburl` on
`upload.wikimedia.org` or `thumb.wikimedia.org`, under `/wikipedia/commons/thumb/`, and may add a
query. Its canonical URL is `https://upload.wikimedia.org` with that path and no query or fragment;
a `thumburl` of another form names no thumbnail. The producer fetches the canonical URL, and every
reader compares canonical URLs. The `wiki` source publishes the thumbnail of each photo that the
compilers choose; other thumbnails are not published content. Full API envelopes, rejected image
payloads and request logs are not permanent shared content. Required proofs and notices must
survive compaction.

The producer of `wiki` resolves explicit links to canonical subjects and retains the identity
proofs. It acquires the entity, dependency, article and image inputs of the subjects that the
compilers select, and retains each successful response before the next request. A region compiles
from the shards of a `wiki` version, with its OSM associations and the compiler policy, and makes no
Wikimedia request. A fact that the version lacks is no content; the step counts it.

Acquisition returns confirmed present or confirmed missing facts. Transport failure, incomplete
identity or language-link evidence, incomplete Commons metadata pagination and server pressure
leave work unresolved. An interrupted or failed run of the producer publishes no version.
The next run reuses its successful responses.

### Compact facts

Each compact JSON object repeats its kind, key, status, identity and revision where present.

| Kind | Compact fact |
| --- | --- |
| `entity` | Supported labels, relevant ranked claims and supported sitelinks |
| `link` | Canonical subject and the sitelink, redirect or language-link evidence used to resolve it |
| `article` | Wiki, page id, title, revision, lead HTML, licence and original notices |
| `commons` | File identity, description revision, file revision, categories and image metadata |
| `mediainfo` | MediaInfo identity, revision and ranked P180 statements |
| `category` | One bounded nonrecursive member response, limit and continuation proof |
| `file` | File identity and revision, plus a separately retained image asset pin |

A category response has no invented page revision. Its digest pins the bounded membership
observation. `bounded`, `limit`, `limit_reached` and `truncated` describe its scope. Required
metadata pagination must finish; a bounded category response may retain continuation without
following it.

An image asset has relative `path`, `sha256`, `bytes`, `url` and `input` fields. The producer
writes `thumbnail500` with the canonical thumbnail URL. The compiler also accepts original bytes
that match the source URL and SHA-1. The shards hold the JSON facts and every asset that they
reference. Request envelopes stay in the work directory of the producer.

An article pin records the resolved page's actual Wikidata item and alias proof. A redirect to
another subject is a present source fact. Compilation rejects that article for the requested subject
and records an identity omission. Other eligible languages remain usable.
A QID subject requires the article's matching Wikidata item. A no-item
article remains eligible for a confirmed synthetic Wikipedia subject.

A thumbnail file fact retains `revision_before` and `revision_after` witnesses. Both match the
canonical filename, file timestamp and SHA-1. The compiler checks the description revision when
present and the credit fields otherwise. A retained thumbnail without both coherent witnesses
does not become a shared file pin.

## Selection and projections

Landmark records give the category. Peak associations give the OSM node and article id.
The landmark view records policy exclusion and no matching category under one omission reason.
The compilers skip points outside the region and record omissions for identity failure, absent
source content, unsupported text, credit rejection and image rejection. A selected article
states the default language and the locale entities used to choose it. A selected photo carries
its file identity and revisions.

Landmarks require usable supported article text. Peaks may have article text, a photo, or both. A
peak without content remains an OSM summit. A missing optional article or photo does not invalidate
a map. An unresolved source failure remains visible in preparation and does not masquerade as
optional absence.

One acquired subject can produce both collections. Landmark OSM links, hours and routable approaches
remain separate from peak node ids and summit coordinates. Peak records never enter the landmark or
service-place query collection. Regional clipping selects associations without changing the subject
identity.

The article text is the first sentence of the lead, and the second sentence when both fit the
device pages. The device projection contains this text as at most four pages, wrapped between
words to the device line, required attribution and 216 × 240 RGB222 images under the OBCM
contracts. It works offline. The planner projection contains selected subject identity, location,
category, the same text as one paragraph without the device line and page breaks
([planner-release.md](planner-release.md)), provenance, online image references and required
credits. Routing data and downloaded iOS routing maps contain no image payload. Offline planner
detail retains useful text and explains an unavailable photo. Both projections derive from the same
selected inputs and policy.

## The `wiki` source

The prepared source `wiki` ([obc-data](obc-data-producers.md#wiki)) holds the compact facts of OSM
objects with a valid `wikidata` or `wikipedia` link in the selected coverage. Its version has these files:

| Path | Holds |
| --- | --- |
| `cells/<i>-<j>.tar.zst` | The facts of each subject whose box touches the `2^20` µdeg OBCA cell `(i, j)`; `<i>` and `<j>` have four digits or more |
| `common.tar.zst` | The classes, and the facts of each subject without a box or whose box touches more than 16 cells. A version that [extends](obc-data-producers.md#wiki) another keeps the earlier fact keys in each shard |
| `index.json` | `shards`: `path`, `sha256`, `bytes` and `facts` of each shard; `counts`: the subjects that the run read, those in `common`, those missing a link fact for at least one tag, the unresolved work of each kind, and the distinct subjects whose photo compile failed (`photo_compile_failures`) |

The version manifest records the coverage, the article languages and `publish_text` of its run.
An extension keeps earlier articles when it prepares fewer languages. It keeps the newest revision
of each fact. For Commons photos it selects the newest upload with matching metadata and carries
its asset. A description edit breaks a tie in upload time, so the credit stays with its witness.
Regional preparation selects
subjects from the regional extracts or a bounding box in the planet before it asks Commons.
For a selected subject's sitelink in an excluded language, acquisition records a `missing` article
with `reason: "language_not_prepared"`. A retained earlier article takes precedence. Without
published text, every article becomes a missing stub and supplies no lead image. Subject identity still
uses the supported-language order; incomplete canonical identity proof remains unresolved work.

A shard is a tar under zstd. Its members are `content/<kind>/<sha256>.json`, as the shared content
of a step names them. A fact that two shards need is in both, with the same bytes. A subject has its
entity, its links, the locales of the bounded P131 traversal and the articles that the compilers
read. A fact that the version lacks is no content. A member `content/assets/<sha256>` is the 500 px
thumbnail of a photo that the compilers choose for a subject; the device cell steps convert it to
the device format.

The producer asks Commons in rounds: the categories of the subjects that the compilers select, then
the metadata of their photo candidates (P18, the lead images of their articles and the members of
their categories), then the thumbnails of the files that the compilers choose. A thumbnail that
fails the checks of a compiler makes it choose another file, so the last round repeats for the
subjects with new files until it asks no new file. Without published text, each article of the
version is a fact with its key and the status `missing`: the compilers of the producer and of the
readers see no article, and choose no lead image. Each round asks only for what the rounds before
have not answered, with these limits: one request at a time, at most four a second, `maxlag` 5,
`Retry-After`, three backoffs on 429 and 503, and media at 3 MB/s. When Wikimedia is busy, the
producer waits ten minutes, then twice as long each time up to two hours, and asks again. A subject
whose compile fails alone has no photo in the version: the producer logs it and `index.json` counts
it. When more than half the subjects of a chunk of two or more fail, or on an I/O error, the run stops.

## Photo fallback and reachability

Photo order starts with explicit P18, then identity-checked Wikipedia lead images. A nearby camera
position or matching filename is not subject evidence.

Fallback uses one directly claimed P373 category, one nonrecursive category response and at most the
file bound in `fallback` of [`photo-pools.json`](photo-pools.json). Continuation beyond that bound is
a complete bounded outcome. The record states the limit reached. Files require subject evidence and
valid credits.

The archive holds the versions of `wiki`. A bake reads the common shard and the available cells
of its area from its pinned version. A warm bake uses the cached shards, and another machine gets
them from the archive. When a new version refreshes the facts, the content layers and the layers
that read them bake again. Other thumbnails, full originals, rejected candidates and request logs
are not published. The device cell layers publish the final device images.

`Content.aliases` maps exact Wikidata aliases to canonical subject ids. `Content.wikipedia_aliases`
maps proven `language:title` aliases of accepted article variants to those ids. Planner search uses
these exact identities for OSM association. Peak node ids and OSM coordinates remain the regional
association. Online photo credits omit device transform notices. A photo reference includes
`file_identity`, `page_revision` and `file_revision`; incomplete provenance gives a source-page
link. Consumers recheck that identity before displaying online photos. A mutable CDN URL is not a
permanent certificate for future bytes.
