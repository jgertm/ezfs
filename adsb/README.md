# Recordings from adsb.lol

This crate gets the trace of a flight from [adsb.lol](https://github.com/adsblol/globe_history_2026) and past weather reports from the [Iowa Environmental Mesonet](https://mesonet.agron.iastate.edu/request/download.phtml).
The [server](../server/src/main.rs) and the native program use it. The [search](../recording/src/fetch.rs) is a pure function that asks for ranges of bytes.

A link gives only the address of the aircraft and the time. The crate asks three fixed hosts and the file hosts of GitHub.
It does not ask ADS-B Exchange, or a host from a link.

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
- If a host asks for a delay, the crate asks nothing until the delay ends. The player sees "The recording cannot be had now".
- The directory of the traces has a maximum size of 256 MB. The crate deletes the oldest files first.
- The public site does not have this service. The page [index.html](index.html) says so.

## Licence

The traces have the Open Database License 1.0. Each answer of the server gives the licence and the source in its `Link` header.
The [credits](../third_party/adsb_lol/credits.toml) name both sources. The files stay unchanged.

## Glossary

| Term | Meaning |
|---|---|
| Address | The six hexadecimal digits that identify the transponder of an aircraft |
| Trace | All reports of one aircraft on one UTC day |
