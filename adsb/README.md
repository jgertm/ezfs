# Recordings from adsb.lol

This crate gets the trace of a flight from [adsb.lol](https://github.com/adsblol/globe_history_2026) and past weather reports from the [Iowa Environmental Mesonet](https://mesonet.agron.iastate.edu/request/download.phtml).
The [server](../server/src/main.rs) and the native program can use it. By default, they do not, and they ask no other host for recordings or weather. The [search](../recording/src/fetch.rs) is a pure function that asks for ranges of bytes.

A link gives only the address of the aircraft and the time. The crate asks three fixed hosts and the file hosts of GitHub.
It does not ask ADS-B Exchange, or a host from a link.

## Turn it on

The option `--fetch-recordings` turns the service on for a test. The menus have no setting for it.

1. Run `bazelisk run --config=rbe //server -- --fetch-recordings`.
2. Open an aircraft and a day on an ADS-B Exchange map. Copy the address of the page.
3. In the simulator, open the pause menu and select **Open ADS-B link**. Paste the address.
4. As an alternative, open `/adsb?url=` with the address after it.

In the native program, use `--fetch-recordings --adsb LINK`.

The flight has the weather report of the nearest airport at that hour. Weather settings in the address replace the report.
The address then contains the recording, the time, and the weather. It opens the same flight on a server with this option.

## Days

| Day | Result |
|---|---|
| Before 16 February 2023 | "No recordings before 16 February 2023" |
| A past day | The trace of the full day from the archive |
| Yesterday, before the archive is published at approximately 03:30 UTC | The last 24 hours from the API |
| Today | The last 24 hours from the API |

The archive of a day has 1.4 GB to 3.5 GB and no index. The first search in a day read 33 MB in 16 s.
The program then keeps a map of that archive in memory. Three subsequent searches in the same day read 0.1 MB to 18 MB in 1.1 s or less.

## Limits

- One search operates at a time. Four can wait.
- A visitor can start 20 searches in one hour. The network address identifies the visitor.
- If a host asks for a delay, the crate asks nothing until the delay ends. The player sees "The recording is not available now".
- The server keeps the traces in `~/.local/state/ezfs/traces`. The native program keeps them in `~/.local/share/ezfs/traces`.
- The directory of the traces has a maximum size of 256 MB. The crate deletes the oldest files first.
- The public site does not have this service.

## Licence

The traces have the Open Database License 1.0. Each answer of the server gives the licence and the source in its `Link` header.
The files stay unchanged. The [weather reports](https://mesonet.agron.iastate.edu/disclaimer.php) are in the public domain.
The credits do not name these sources, because the shipped page does not use them. Add them before a release that does.

## Glossary

| Term | Meaning |
|---|---|
| Address | The six hexadecimal digits that identify the transponder of an aircraft |
| Trace | All reports of one aircraft on one UTC day |
