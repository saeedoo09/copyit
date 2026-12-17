<p align="center"><img src="app/src-tauri/icons/logo.svg" width="72" alt=""></p>

<h1 align="center">copyIT</h1>

<p align="center">A fast, careful file copier for Windows, in English and Arabic.<br>
<a href="README.ar.md">العربية</a></p>

<p align="center"><img src="docs/copying-en.png" width="420" alt="copyIT copying 1,247 items"></p>

## What it does

- **Copies and moves** files and folders with one clear window per job: progress,
  speed, time left and every file as it's done.
- **Asks before overwriting.** "Replace if newer" is suggested; your choice can
  apply to all the files in the job.
- **Verifies every copy** by reading it back from the disk and comparing BLAKE3
  hashes. Moves are always verified before the original is deleted.
- **Never leaves half a file.** Each file is written under a hidden temporary
  name and only renamed once it's complete.
- **Keeps going.** A file that's in use is retried 3 times and then skipped; at
  the end the failures are listed by reason, with Retry.
- **Resumes after a shutdown.** If Windows restarts mid-copy, copyIT offers to
  carry on where it stopped.
- **Fits into Windows:** the right-click menu ("Paste with copyIT", "Copy to…"),
  drag and drop, taskbar progress, light and dark themes, the Windows accent
  color, Mica.
- One job per drive at a time, so two copies don't slow each other down.
- Long paths, hidden files, empty folders, dates and attributes are all kept.

## Install

Download from [Releases](https://github.com/saeedoo09/copyit/releases):

- `copyIT_…_x64-setup.exe`: installs for your user only, no administrator rights.
- `copyIT_…_x64-portable.zip`: unzip and run, nothing is installed.

Windows 10 and 11, 64-bit.

## From the command line

```
copyit copy <files…> --to <folder>
copyit move <files…> --to <folder>
copyit paste [--move] <folder>     copies (or moves) what's on the clipboard
```

## Building

You need Rust (stable) and Node.js 20.

```
cd app
npm ci
npx tauri build
```

`cargo test -p copyit-core` runs the copy engine's tests.
`node app/tests/screens.cjs <folder>` takes screenshots of every screen with a
fake backend. Releases are made by GitHub Actions: see
[packaging/SIGNING.md](packaging/SIGNING.md).

| Folder | What's in it |
|---|---|
| `crates/copyit-core` | The copy engine: planning, copying, verifying, moving. No user interface. |
| `app/src-tauri` | The Windows program (Tauri): windows, jobs, settings, history, Explorer integration. |
| `app/ui` | The pages, in plain HTML, CSS and JavaScript. |
| `packaging` | Installer hooks, release scripts, winget. |

## License

[MIT](LICENSE). Icons by [Lucide](https://lucide.dev) (ISC); fonts Inter and
IBM Plex Sans Arabic (SIL Open Font License).
