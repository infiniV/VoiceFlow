# Model management

The Speech model page (Settings, `/settings/model`) lists the built-in speech-model catalog with each model's status (Missing, Downloading, Ready), lets the user select one (loading it, or downloading it first), import a local GGUF/whisper.cpp file as a `custom:` model, and delete downloaded or imported models.

## Sub-features

- `model-catalog` `list_models` returns every catalog model with `status` and `selected`.
- `model-select` selecting a model on disk loads it and persists `stt.model`.
- `model-import` importing a local GGUF copies it in as `custom-<name>.gguf` and lists it with a `custom:` id.
- `model-use-imported` an imported model can be selected and transcribes.
- `model-delete` deleting a model marks it `Missing` and removes the file.
- `model-download` download with progress events (network; see Gotchas).

## How to get to it (user POV)

- Settings, "Change the speech model": the four suggested models, then "Every model" with the rest and "Use a model file…". Words on the buttons: Download, Stop, Try again, Use, Delete. (Not reachable headless; same commands: `list_models`, `select_model`, `download_model`, `cancel_download`, `delete_model`, `import_model_file`.)
- Setup has no model step: the default model downloads from step 2 on, in the strip at the bottom (`download_model`, `ModelEvent`). A dictation made meanwhile is kept and written when the model is ready: agent-e2e `setup.*`.

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md` (fresh instance; `select_model` not yet required).
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-models; mkdir -p $EV`.

- **Catalog.** Run `scripts/vf-agent call list_models | tee $EV/models.json`. Every row has `spec.id`, `spec.file`, `status`, `selected`; `cohere-2-nano-q4` is `Ready` (linked by `start`), most others `Missing`; exactly one row is `selected` (default `cohere-2-nano-q8`, `Missing`).
- **Select.** Run `scripts/vf-agent call select_model '{"id":"cohere-2-nano-q4"}'`. Reply `{"ok":null}`; `app.log` gains `stt model loaded: cohere-2-nano-q4 on cpu`; `list_models` now marks it `selected`; `get_settings` has `stt.model` `cohere-2-nano-q4`.
- **Import.** Copy the model under a new name and import it. Run `cp /data/voiceflow-v2/spikes/models/cohere-nano-Q4_K_M.gguf $VF_AGENT_DATA/my-model.gguf; scripts/vf-agent call import_model_file "{\"path\":\"$VF_AGENT_DATA/my-model.gguf\"}" | tee $EV/import.json`. The reply row has `spec.id` `custom:my-model`, its sha256 and size; `$VF_AGENT_DATA/models/` gains `custom-my-model.gguf` and `custom-my-model.gguf.vfmodel.json`.
- **Use the import.** Run `scripts/vf-agent call select_model '{"id":"<custom id>"}'`, `app.log` gains `stt model loaded: custom:my-model on cpu`; a dictation (`dictation.md`) then records `stt_model` `custom:my-model`.
- **Delete.** Re-select `cohere-2-nano-q4`, then run `scripts/vf-agent call delete_model '{"id":"<custom id>"}'`. `ModelEvent` with `"status":"Missing"`; `custom-my-model.gguf` and its `.vfmodel.json` are gone; `list_models` no longer lists it.
- **Bad import.** Run `scripts/vf-agent call import_model_file '{"path":"/data/voiceflow-v2/spikes/models/jfk.wav"}'`. Exit 1 with `{"err":{"code":"internal","message":"… is not a GGUF or whisper.cpp model"}}`.
- **Proof.** Run `scripts/vf-agent collect $EV` and keep `models.json` from before and after.

## Gotchas

- `select_model` on a model (or VAD) that is not on disk starts a **network download** instead of loading. Check `ls $VF_AGENT_DATA/models` first; don't select catalog models you have not linked.
- `download_model` needs the network and Hugging Face: NOT VERIFIED in routine runs. If you must, run it on a throwaway data dir, wait for `ModelEvent … "Ready"`, and say it touched the network.
- `delete_model` on a symlinked catalog model deletes the **symlink** in `DATA/models`, not the shared file in `/data/voiceflow-v2/spikes/models`; still, only delete imports or copies.
- Importing copies the whole file (hundreds of MB) into `DATA/models`; remove the data dir afterwards.
