# Contributing to EvPlayer

Thank you for wanting to help. This page explains how to report a problem and how to send a change. How the code is organized, written and tested is in [AGENTS.md](AGENTS.md) (in Russian). If you work with an AI assistant, give it that file first.

You can write issues and pull requests in English or Russian.

## Bugs and ideas

[Open an issue](https://github.com/Evire1337/evplayer/issues/new/choose).

- **A bug:** what happens, what you expected, how to repeat it, your system (Windows, Linux or Android) and the EvPlayer version from **Settings → About**.
- **An idea:** what is missing and what it would let you do.

Before you start on something large, open an issue and ask. The author may already be working on it, or may have a reason not to add it.

## Sending a change

Only the author can push to this repository. Everyone else sends a **pull request**, and the author reviews each one by hand.

### 1. Make the change

1. Fork the repository.
2. Create a branch from **`native/rust`**. Releases come from it; `main` has no code, and `tauri` is the old version, up to 0.7.6.
   ```bash
   git clone -b native/rust https://github.com/<your-login>/evplayer.git
   cd evplayer
   git switch -c fix/short-name
   ```
   Name the branch `fix/…` for a fix, `feat/…` for a new feature or `docs/…` for documentation.
3. Keep one task per branch, and commit after each finished piece.

EvPlayer is two players in one repository, and a feature usually belongs in both:

| Folder | What it is |
|---|---|
| `native/` | the Windows player (Rust) |
| `src/`, `src-tauri/` | the Linux and Android player (TypeScript, Tauri) |
| `shared/` | Rust code both players use, and `shared/checks/`, the cases both have to pass |

If you can only do one of them, say so in the pull request.

### 2. Check it

Run the checks for what you changed. The [README](README.md#build-from-source) lists what you need to install.

| You changed | Run |
|---|---|
| `src/` | `pnpm typecheck` and `pnpm test` |
| `native/` | `cargo test` in `native` |
| `src-tauri/` | `cargo test` in `src-tauri` |
| `shared/` | `cargo test` in `shared`, `native` and `src-tauri`, and `pnpm test` |

New logic needs a test. For a change you can see, run the app and look at it too.

### 3. Open the pull request

Open it against **`native/rust`** in `Evire1337/evplayer`. The template asks for:

- what changes for the user, in plain words;
- why, with a link to the issue if there is one;
- how you checked it: systems, steps, new tests;
- screenshots or a video, if the look changes;
- a link to the contribution issue, described below.

You can open it as a draft and press **Ready for review** when it is done.

Pull requests do not start any builds. The author starts the checks and the test builds in GitHub Actions when reviewing.

### 4. Open a contribution issue

Each pull request from an outside contributor comes with a short issue that records what was added, so that all contributions can be found in one place.

1. [Open a new issue](https://github.com/Evire1337/evplayer/issues/new/choose) and choose **Contribution**. The label `вклад` ("contribution") is added for you.
2. Fill in what was added and link the pull request.
3. Put a link to this issue in the pull request.

### 5. Review

- Comments come in the pull request. Answer them with new commits to the same branch.
- When everything is fine, the author merges the change and closes the contribution issue. The change comes out with the next release.
- If the change does not fit the project, the author explains why and closes the pull request.

## Commit messages

Write them in English. The first line says what changed for the user, often with the area in front:

```
Jam: guests no longer play their own songs when only the host may
```

## What not to send

- Changes to the version, the signing and update keys, or the release setup. The author does these.
- Several unrelated changes in one pull request.
- Code copied from other projects without a compatible license. EvPlayer is under the [MIT license](LICENSE), and your contribution will be too.

## For the author: the task board

Tasks are kept on a [private board](https://github.com/users/Evire1337/projects/2), which the author and their AI assistant maintain. Issues that are taken on are added to it.

- **A card** has a title that says what the user gets, with the area in front (`Android: a medium-size widget`), and a description: what is wrong or missing, what the result should be, how to check it.
- **Status:** `Todo` is written down and not started. `In Progress` is being worked on, or done but not yet tried for real. `Done` is done and checked.
- **Категория** (category): `What is wanted` is a wish nobody has started. `Нововведение` ("new") is anything decided on, in progress or done. When work on a wish starts, move it to `Нововведение` and `In Progress`.
