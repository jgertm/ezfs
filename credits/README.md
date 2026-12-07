# Credits

The Credits menu shows data providers, licences, source links, and changes to data.
It also lists the Rust crates in the WebAssembly program.
The page displays the OpenStreetMap attribution beside the Credits control.
Include that attribution when you publish a gallery image without the control.

## Add a data source

1. Add the source record to `third_party/<module>/credits.toml`.
2. Quote the provider's licence statement in the record.
3. Record the source address and the date of the licence check.
4. Export the file from the module's `BUILD.bazel`.
5. Add the record to `//credits:credits`.
6. Run `bazelisk test //credits/... //app:credits_test`.

Use the [record format](gather.py) for required fields.
The [licence check](check.py) lists supported licences and their requirements.
Each licence has a short name for the Credits list (`SHORT` in [gather.py](gather.py)). The build fails for a licence without a short name.

## Source terms

The project offers its derived OpenStreetMap road tiles under ODbL 1.0.
The [tile format](../road/src/tile.rs), [generator](../paver/), and [source record](../third_party/openstreetmap/credits.toml) accompany this offer.
The project also treats extracted map records and derived bridge, airport, and shore databases as ODbL data.
The classification of raster water coverage remains an open question. The project supplies the attribution and the build method.

The atmosphere and star colours use CIE colour-matching functions.
The project treats the computed colours as results of calculations. The source table has a share-alike licence.
See the [sky records](../third_party/sky_data/credits.toml) for the terms and the changes to each source.

Some providers give no explicit licence. The sky records identify the Bright Star Catalogue and the ozone cross-sections.
The [lidar records](../third_party/noaa_lidar/credits.toml) identify the surveys with this condition.
