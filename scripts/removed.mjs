// What 2.0 took out, and a folder only one computer had. scripts/lint-repo.mjs looks for the names in code, scripts/lint-docs.mjs for both in the pages.
export const removedNames =
  /\b(edit_selection|read_selection|CleanupPrompt|PromptsEditor|prompts_(im|ex)port|pause_media|mpris|OutputMode::Type|type_text|platform_typer|Fuzzy|XxHotkey|summarize_chunked|e2e-linux|perf-(matrix|soak)|CONTRACTS)\b|\/data\/voiceflow|stt\.incremental|hotkeys\.command/;

/** The same features in the words a page would use, and version 1's parts. */
export const removedWords =
  /\b(command mode|type mode|prompt library|paus(e|es|ing) (media|music)|media pause|mpris|fuzzy (rules?|match\w*)|cuda|pyloid|pyside6?|faster-whisper|ctranslate2|src-pyloid|inno setup|tar\.gz|pnpm run (setup|dev|build:\w+))\b/i;
