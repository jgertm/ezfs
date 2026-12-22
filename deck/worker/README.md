# Deck worker

The Steam Deck is a remote execution worker of [BuildBuddy](../../tools/buildbuddy/README.md). It runs the actions that need its GPU.
[`run_on_deck`](defs.bzl) declares such an action. The constraint `//platforms:steam_deck` sends it to the Deck.

| File | Function |
|---|---|
| [worker.py](worker.py) | The service on the Deck. It starts the executor of BuildBuddy in a sandbox and writes the state of the Deck to a file. |
| [when_idle.py](when_idle.py) | Runs the command of an action while the state is `idle`. |
| [install.py](install.py) | Puts the worker on the Deck. |

## Install the worker

1. Make an API key at app.buildbuddy.io with the option **Executor key (for self-hosted executors)**.
2. Write the key to a file with mode 600.
3. Install the worker.

   ```sh
   bazelisk run //deck/worker:install -- deck@steamdeck.local --key-file <file>
   ```

4. Delete the file.
5. On the Deck, turn off the automatic suspend for external power.

The worker starts with the Deck. Run the command without `--key-file` to update the worker. An update stops the action that runs.
Use `--remove` to remove the worker, its cache, and its key.

## Check the worker

1. Delete the result of the last check. Bazel then starts the action again.

   ```sh
   rm -f bazel-bin/deck/worker/hello.txt
   ```

2. Run an action on the Deck.

   ```sh
   bazelisk build --config=rbe --noremote_accept_cached //deck/worker:hello
   ```

3. Read the log of the worker on the Deck with `journalctl --user -u deck-worker`.

## A player goes first

The Deck is idle when all these conditions are true:

- It has external power.
- Steam runs no game, and no other ezfs program runs.
- Nobody touched the controls, the touchscreen, or a connected input device for 60 seconds.

An action waits until the Deck is idle. If the Deck becomes busy, `when_idle.py` kills the command in less than one second.
The command starts again from the beginning when the Deck is idle. Thus a command must not read its own outputs.
Three actions run at a time. Each has its own process, and they share the GPU.

## An action alone

An action that measures time must not share the Deck. Give its rule `exec_compatible_with = ON_DECK_ALONE`.
BuildBuddy starts such an action when the other actions have ended. It starts no other action until this one has ended.

## A server between actions

`run_on_deck` with `action` starts a server that stays in memory for the subsequent actions. Actions with the same program and `arguments` share a server.
The server reads one JSON list of arguments per line. It answers each line with an exit status.

`when_idle.py` stops the server in these conditions:

- The Deck becomes busy. The action starts again on a new server when the Deck is idle.
- No action uses the server for 60 seconds.
- The Deck has less than 3 GB of free memory, and no action uses the server.

Bazel gives each server a key: the content of its program and its data, and the `arguments`.
A change to one of these starts a new server. Thus a server never does the action of a different build.
BuildBuddy keeps the files of the last action in the directory (`preserve-workspace`). Without this property, it loses the outputs of a second action.

If the Deck sleeps or is off, BuildBuddy has no worker for the action. The action fails with `No registered executors`.

## Sandbox

The system is read-only in the sandbox. An action does not see Steam, the games, or the installed ezfs.
Its inputs are a FUSE file system, which downloads a file when the action first reads it.
The driver keeps compiled shaders between actions.

The sandbox protects the Deck from errors, not from hostile code: an action has the network and can read the executor key.
Only the code of a person with write access to the repository gets to the Deck:

- The repository setting **Pull requests: Collaborators only** lets no other person open a pull request.
- GitHub gives no secrets to a pull request from a fork.

Before you change that setting or add a collaborator, make sure that you trust their code on the Deck.
