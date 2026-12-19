# Query model development

Run these commands from this folder. The [parent setup](../README.md#setup) installs the runtime.

## Audit and evaluate without training

The audit only needs the release data tarball and the Git tag (fetch it if absent).
It checks the SHA-256 and reads the members directly, independent of any local generation.
The two model runs need the pinned export in `../data/model` from setup.

```sh
git fetch origin tag spike/query-parser-v2
gh release download spike/query-parser-v2 -R timohueser/OpenBikeComputer -D ../data/training -p query-parser-v2-data.tar.gz
python3 audit.py
npm run test:model --prefix ..
UV_PROJECT_ENVIRONMENT="$PWD/../.venv" uv run --locked --project ../../.. --group search-runtime python interpretation.py
```

[audit.py](audit.py) emits JSON lines. The release tag pins the generator, templates, spike
decoder tests and export recipe. The generator filters clean examples through the decoder,
then adds noise and shuffles before splitting. Both partitions share templates and name pools.
The current generator omits rerouting. The runtime keeps `reroute` at intent index 10 and
decodes it as `none`. Unsupported counts check archived requests against today's schema.

- Counts are rows. Short means at most two words containing letters or digits, compound means
  a request name with a space or hyphen. Noise flags are absent. Possible swaps are a proxy
  using rare words (at most two occurrences) one adjacent swap from a common word (at least
  five letters and twenty occurrences in that language and split).
- Exact compares complete strings. Normalized uses NFC, case folding and collapsed whitespace.
  Both span languages unless prefixed with `same`. Decoder fixtures have no language field.
  IDs identify full normalized matches, with one-based lines for archived rows. Substring-only
  counts the entire normalized query inside a longer source after excluding full matches.
  Short substrings have one whitespace-delimited word.
- Shared patterns mask request names and numbers within language and request type. These
  approximate repeated phrasing since the archive lacks template IDs. Shared entities compare
  request names. Vocabulary checks use whole domain tokens and place entries. The vocabulary
  cut also uses six FrequencyWords lists with case and elision variants. Timing queries serve
  as tokenizer checks and, followed by Tatoeba up to 200 rows, select fp32 exceptions for int8.

`test:model` retains the legacy diagnostic, including its whole-text place fallback and partial
credit outside scope. The [spike README](https://github.com/timohueser/OpenBikeComputer/blob/spike/query-parser-v2/spike/query-parser/README.md)
records test-driven fixes. Neither that suite nor [development.py](development.py) is unseen.
Keep both out of template and lexicon work.

[interpretation.py](interpretation.py) uses the pinned parser by default. Pass
`--candidate speed/work/onnx/checkpoint` to compare a local export without replacing the pin.
It runs the parser once per eligible text and
replays its output only if the [fixture](../test/interpretation.mjs) receives an inference
call from `searchRuntime.query`. Each JSON line includes the predicted intent and word labels,
decoded request, submitted request, ignored words, destination and direct controls.
`invoked` counts parser calls. `inferred` excludes calls refused at the token limit.
Predictions on bypassed text are diagnostic only. Text over 80 characters stays in the planner
denominator. Overflow is measured with the actual tokenizer. The summaries count by language,
family and their intersection.

- `exact` compares final canonical requests. `interpreted` also checks the specified ignored
  phrase and credits a deliberate `none` with a fallback notice on unsupported input.
  `dropped` lists absent fields and `changed` lists wrong values. A silent error has
  neither ignored words nor a notice, including a silent bypass.
- `passed` additionally requires the allowed first destination, an empty refusal or the
  specified edit proposal. A category stop must match the direct control and an eligible
  mapped source in the requested interval. `top1` counts acceptable first hits out of `topN` lookups,
  even on a wrong interpretation. `wrongEdit` and `silentEdit` count proposed changes. Nothing
  is applied. Task counts require all variants to pass, with illustrative Wilson 95% intervals.
  Synthetic stress cases cannot estimate rider accuracy.

## Blind Swiss comparison

Keep the sample outside Git and CI. Give independent writers only the rider goals. Have
a separate reviewer check each language before anyone sees predictions. Freeze the decoder,
exports and score definition on development data. Never use the blind files with the generator.

The sample directory holds `tasks.jsonl` with a unique string `group`, `family`, canonical
`request` and mapped `point` (longitude, latitude) per task. The four language files
(`en.tsv`, `de.tsv`, `fr.tsv`, `it.tsv`) have one row per group without a header. Put the
group first, then one or more tab-separated queries. Use `edit` for splits or single category stops and
`unsupported` for refusals. Both count separately from supported lookups.

The Swiss runner verifies both database hashes. Its synthetic three-day line passes
through each mapped point inside the requested interval. Eligible sources come from
the map records, independently of the submitted search. Check the structured controls
before scoring. Each task requires every variant to pass. The paired report gives gains,
losses and Wilson intervals by language and family. Repeated wording and shared scenarios
limit what those intervals say about riders.

```sh
export OBC_SEARCH_DATA=/absolute/path/to/RELEASE/search
../.venv/bin/python blind.py --audit work/blind --prior work/{expanded,mixed,contrasts,focused}/train/*.jsonl work/focused/{exclude,probes,swiss}.jsonl
# Resolve any reported text, pattern or entity overlaps before running either model.
../.venv/bin/python interpretation.py --blind work/blind > work/pin.jsonl
../.venv/bin/python interpretation.py --blind work/blind --candidate speed/work/onnx/focused-u8 > work/candidate.jsonl
../.venv/bin/python blind.py --compare work/pin.jsonl work/candidate.jsonl
```

## Training

Training needs a separate environment with PyTorch:

```sh
UV_PROJECT_ENVIRONMENT="$PWD/speed/.venv" uv sync --locked --project ../../.. --group search-training
```

Restore the base encoder, training data and starting checkpoint from the v2 release.
The runtime pin is separate. Its archive includes the training arguments and input hashes in `training.json`.

```sh
gh release download spike/query-parser-v2 -R timohueser/OpenBikeComputer -D ../data/training
(cd ../data/training && shasum -a 256 -c SHA256SUMS)
tar -xzf ../data/training/query-parser-v2-data.tar.gz
tar -xzf ../data/training/mmbert-small-cut50k.tar.gz
tar -xzf ../data/training/query-parser-v2-checkpoint.tar.gz
```

The archives restore `data/`, `speed/work/cut-50k/` and `work/ckpt-v2/`; Git ignores them. Use
`gen/fetch_names.py` only to refresh the Wikidata names: a refresh changes the generated data.

For a development run continuing the trained tagger, generate training rows only. The
[selector](gen/expand.py) needs the audit inputs above. It removes normalized duplicates,
known evaluation patterns and names, token overflow and examples whose spelling noise
changes the decoded request. It prioritizes route points, sections and non-Latin text
within each shuffled language. The pool still shares template families and names with
the release training data. Keep independent evaluation material out of this workflow.

```sh
export PYTHONHASHSEED=0
for lang in en de fr it; do
  ../.venv/bin/python gen/generate.py --lang "$lang" --n 20000 --seed 23 --filter --dev-share 0 --out "work/expanded/raw/$lang.jsonl"
done
speed/.venv/bin/python gen/expand.py work/expanded --base work/ckpt-v2 --per-language 5120
speed/.venv/bin/python train.py --base work/ckpt-v2 --train work/expanded/train/{en,de,fr,it}.jsonl --out work/continued --epochs 1 --batch 32 --lr 1e-5 --head-lr 5e-5 --seed 23
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/continued --out work/onnx/continued)
```

To preserve the release mix, use `--archive-multiple` instead of selecting a fixed count
per language. It retains eligible release rows and generates the balance for each language
and intent in the current generator. A multiple of two doubles each original count,
including replacements for filtered rows. The seed controls generation independently of
the training seed.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/mixed --base work/ckpt-v2 --archive-multiple 2 --seed 29
speed/.venv/bin/python train.py --base work/ckpt-v2 --train work/mixed/train/{en,de,fr,it}.jsonl --out work/mixed-checkpoint --epochs 1 --batch 32 --lr 1e-5 --head-lr 5e-5 --seed 23
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/mixed-checkpoint --out work/onnx/mixed-u8 --unsigned-weights)
```

To teach the difference between a lookup and an edit, replay 4,000 eligible examples per
language and add 300 pairs each for days and distances, plus 400 route-edge lookups.
Each pair differs by one edit verb. Both halves must pass selection. Use `--exclude FILE`
to reserve additional development queries in JSONL format (`lang`, `text`, `request`).

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/contrasts --base work/mixed-checkpoint --contrast-from work/mixed/train --seed 31
speed/.venv/bin/python train.py --base work/mixed-checkpoint --train work/contrasts/train/{en,de,fr,it}.jsonl --out work/contrast-checkpoint --epochs 1 --batch 32 --lr 6e-6 --head-lr 3e-5 --seed 23
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/contrast-checkpoint --out work/onnx/contrast-u8 --unsigned-weights)
```

To focus on route points, sections, distances and named businesses, replay both preceding
sets and continue from the paired checkpoint. Reserve additional development probes in
`work/focused/exclude.jsonl` if available, passing that file with `--exclude`.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/focused --base work/contrast-checkpoint --focus-from work/mixed/train work/contrasts/train --seed 41
speed/.venv/bin/python train.py --base work/contrast-checkpoint --train work/focused/train/{en,de,fr,it}.jsonl --out work/focused-checkpoint --epochs 1 --batch 32 --lr 5e-6 --head-lr 2.5e-5 --seed 23
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/focused-checkpoint --out work/onnx/focused-u8 --unsigned-weights)
```

For conversational lookups, mix prior commands with questions about rider distance,
route sections, days and businesses. Reserve development probes with `--exclude` on
the generator. After generation, filter out any overlap with retired samples before
training. Keep the next evaluation separate and audit it against all selected rows.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/conversation --base work/focused-checkpoint --conversation-from work/{mixed,expanded,contrasts,focused}/train --seed 53 --exclude work/conversation/exclude.jsonl
mkdir -p work/conversation/selected
for lang in en de fr it; do
  ../.venv/bin/python blind.py --exclude work/blind work/conversation/train/$lang.jsonl > work/conversation/selected/$lang.jsonl || exit 1
done
speed/.venv/bin/python train.py --base work/focused-checkpoint --train work/conversation/selected/{en,de,fr,it}.jsonl --out work/conversation-checkpoint --epochs 1 --batch 48 --group-lengths --lr 9e-6 --head-lr 4.5e-5 --seed 23
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/conversation-checkpoint --out work/onnx/conversation-u8 --unsigned-weights)
```

To emphasize the boundaries of day, section and distance phrases, use
`--constraints-from` with the previous training directories. This mix includes
unsupported requests. Apply the exclusion step above for each retired sample
in turn, passing the filtered rows to the next step.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/constraints --base work/conversation-checkpoint --constraints-from work/{mixed,expanded,contrasts,focused}/train work/conversation/selected --seed 67 --exclude work/conversation/exclude.jsonl
# After filtering the generated training rows into work/constraints/selected/
speed/.venv/bin/python train.py --base work/conversation-checkpoint --train work/constraints/selected/{en,de,fr,it}.jsonl --out work/constraints-checkpoint --epochs 1 --batch 48 --group-lengths --lr 7e-6 --head-lr 3.5e-5 --seed 37
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/constraints-checkpoint --out work/onnx/constraints-u8 --unsigned-weights)
```

For search-bar input, `--short-from` mixes bare names and categories, day and
endpoint keywords, rider radii and route intervals with 15% replay from prior
training rows. Reserve development probes and filter the output against held-out
sets before training. Bare names share a mask, so exclude them by text and entity.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/short --base work/constraints-checkpoint --short-from work/{mixed,expanded,contrasts,focused}/train work/{conversation,constraints}/selected --seed 83 --exclude work/short/exclude.jsonl
```

The `--fallback-from` pool includes short searches and questions about route sections
from the shared `route_section` vocabulary, alongside numeric intervals and endpoints.
It combines numbered days with distances from a route edge and contrasts break
searches with explicit stop commands in both word orders.
To focus training on what reaches inference, generate compact spatial searches and
remove category lookups recognized by the local grammar. This approximates the
submission path without geographic data. Keep name and edit contrasts and one in
five remaining category searches longer than six words. Apply the held-out filters
above to the resulting files. Report actual model invocations in the Swiss replay.

```sh
PYTHONHASHSEED=0 speed/.venv/bin/python gen/expand.py work/rider --base work/constraints-checkpoint --fallback-from work/{mixed,expanded,contrasts,focused}/train work/{conversation,constraints,short}/selected --seed 109 --exclude work/rider/exclude.jsonl
mkdir -p work/rider/filtered
for lang in en de fr it; do
  node gen/fallback.mjs < work/rider/train/$lang.jsonl > work/rider/filtered/$lang.jsonl || exit 1
done
```

For NVIDIA training, check `torch.cuda.is_available()` in the training environment and
pass `--device cuda` to `train.py`. Use a separate environment for a driver-compatible
PyTorch build and record the build suffix. The runtime and export checks use the CPU.

To regenerate the training rows and train:

```sh
export HF_HOME=speed/work/hf PYTHONHASHSEED=0
for lang in en de; do ../.venv/bin/python gen/generate.py --lang "$lang" --n 16000 --seed 7 --out "data/train/$lang.jsonl" --filter; done
for lang in fr it; do ../.venv/bin/python gen/generate.py --lang "$lang" --n 10000 --seed 7 --out "data/train/$lang.jsonl" --filter; done
speed/.venv/bin/python train.py --base speed/work/cut-50k --train data/train/{en,de,fr,it}.jsonl --dev data/dev/{en,de,fr,it}.jsonl --out work/checkpoint --epochs 3
(cd speed && .venv/bin/python export_onnx.py --checkpoint ../work/checkpoint --out work/onnx/checkpoint)
```

`speed/cut_vocab.py` can rebuild the cut encoder from the base model and FrequencyWords
lists. See `--help`. The archived encoder is the stable input for reproduction.

The ONNX export keeps layers with large calibration activations in fp32: plain dynamic int8
quantization of these layers damages the word labels. Keep outlier detection enabled. Labels
refer to `words.split` words. Inference aligns each label with its first tokenizer token.
For a comparison, export the same checkpoint with `--unsigned-weights` and a different
`--out` directory. Check the intent counts in `export_report.json` alongside agreement.
Two models that always select the same single intent can agree on every query. Replay
each export through the decoder and planner as well.

Training writes `training.json` with arguments, dependency versions, and SHA-256 hashes
of the encoder and data inputs. Keep this file with the checkpoint. A seed does not
guarantee identical weights across devices.

Export requires trained heads and a matching `labels.json`. It copies the label contract
and training record into the runtime directory. The runtime rejects a different label
order. Export parity checks do not replace held-out evaluation. Use
`--compression-sizes` only when you need gzip and Brotli measurements.

Evaluate the exported directory before use:

```sh
../.venv/bin/python evaluate.py runtime:speed/work/onnx/checkpoint
```

To try the export locally, keep the existing SQLite files in `data/`. Copy
`model.int8.onnx`, `tokenizer.json`, `labels.json`, and `training.json` from the export
into the parent `data/model/`, then restart the local server. Setup restores the pinned
model, so do not run setup after this replacement. Do not commit generated model files.

`schema.py` owns the finite model language. After a change, run `python3 schema.py` to
write `contract.json`; `test_artifacts.py` fails while the file is stale. After a change of the
search vocabulary, run `python3 lexicon.py marks` to write `marks.json`, the words that the web planner marks while the
rider types; the same test fails while it is stale. `decode.py`
converts word tags to requests.
`runtime.py` runs CPU inference through ONNX Runtime. The local service also supports
UI-only map anchors and cuisine filters; the model does not emit these fields.
