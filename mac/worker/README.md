# Mac worker

The Mac of the user is a remote execution worker of [BuildBuddy](../../tools/buildbuddy/README.md). It runs the actions that measure time on its GPU.
[`run_on_mac`](defs.bzl) declares such an action. The constraint `//platforms:m1_pro_mac` sends it to the Mac.

| File | Function |
|---|---|
| [worker.py](worker.py) | The program that macOS starts. It starts the executor of BuildBuddy in a sandbox and writes the state of the Mac to a file. |
| [when_idle.py](../../deck/worker/when_idle.py) | Runs the command of an action while the state is `idle`. The [Deck](../../deck/worker/README.md) has the same file. |
| [sandbox.sb](sandbox.sb) | The limits of the sandbox. |
| [install.py](install.py) | Puts the worker on the Mac. |

## Install the worker

The Mac needs Apple silicon and the command line tools of Xcode. It does not need SSH access.

1. Make an API key at app.buildbuddy.io with the option **Executor key (for self-hosted executors)**.
2. Build the package. Copy it to the Mac.

   ```sh
   bazelisk build --config=rbe //mac/worker
   ```

3. On the Mac, open the package in a new directory.

   ```sh
   mkdir mac-worker
   tar -xf mac-worker.tar -C mac-worker
   ```

4. Install the worker. Give the key on the standard input.

   ```sh
   pbpaste | /usr/bin/python3 mac-worker/install.py --key-file -
   ```

The worker starts when the user logs in. It is in `/Users/Shared/ezfs-worker`, which only the user can read.
Run `install.py` without `--key-file` to update the worker. An update stops the action that runs.
Use `--remove` to remove the worker, its cache, and its key.

## Check the worker

1. Delete the result of the last check. Bazel then starts the action again.

   ```sh
   rm -f bazel-bin/mac/worker/hello.txt
   ```

2. Run an action on the Mac.

   ```sh
   bazelisk build --config=rbe --noremote_accept_cached //mac/worker:hello
   ```

3. Read the log on the Mac in `/Users/Shared/ezfs-worker/worker.log`.

## The user goes first

The Mac is idle when all these conditions are true:

- It has external power.
- No program keeps the display on, as a video or a call does. The command `caffeinate` does not count.
- Nobody touched the keyboard, the mouse, or the trackpad for 60 seconds.

An action waits until the Mac is idle. If the user comes back, `when_idle.py` kills the command in less than one second.
It starts the command again from the beginning when the Mac is idle.

The Mac does not go to sleep while a command runs. If the Mac sleeps, BuildBuddy has no worker for the action.
The action fails with `No registered executors`. Thus the presubmit has no action for the Mac.

## Sandbox

An action writes only to the directory of the worker and to temporary directories. It cannot read the files of the user.
The first action downloads all its inputs, approximately 2.6 GB. The cache has a maximum of 8 GB.

The sandbox protects the Mac from errors, not from hostile code: an action has the network and can find the executor key.
The [conditions of the Deck](../../deck/worker/README.md#sandbox) for a person with access to the repository also apply here.
