# Mac worker

The Mac measures the browser on Apple silicon. It runs one action at a time.
The worker connects to the build host through SSH. The keeper and the worker listen on loopback addresses.

## Owner controls

Run these commands on the Mac.

| Task | Command |
|---|---|
| Show the worker state | `ezfs-mac-worker status` |
| Enable the worker | `ezfs-mac-worker on` |
| Disable the worker | `ezfs-mac-worker off` |

The log is at `~/Library/Logs/ezfs/mac-worker.log`.
The cache is at `~/Library/Caches/ezfs/mac-worker/`.

## Set up the Mac

1. Configure SSH access to the build host from the Mac.
2. Clone the repository into `~/.local/share/ezfs/repo`.
3. Put the SSH destination in `~/.config/ezfs/mac-worker-server`.
4. Enable `modules/ezfs.nix` in the owner's dotfiles.
5. Run `./bootstrap` in the dotfiles checkout.

The LaunchAgent runs in the graphical session so Chrome can use the GPU.
A second device needs a separate pool to identify its timings.
See the [gallery guide](../../gallery/README.md#performance) for the benchmark commands.
