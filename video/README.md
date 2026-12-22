# Video

This library writes the pictures of the simulator to an MP4 file. The [native program](../native/README.txt) uses it for `--video`.

The video is H.264, 4:2:0, with the colors of BT.709. Browsers and usual players can play it.
[OpenH264](https://github.com/cisco/openh264) encodes the frames on the processor. The build compiles it from source.

The same frames give the same file:

- The quantizer is constant. No frame has less quality because of a limit on the bits.
- Each group of 30 frames has its own encoder. The groups are encoded on different threads.
- The file contains no date.

| Limit | Value |
|---|---|
| Smallest picture | 16x16 |
| Largest picture | 3840x2160 |
| Size of a side | Even. An odd side loses one pixel. |
| Sound | None |

## File format

[mp4.rs](src/mp4.rs) writes one track with all frames in one chunk.
A `uuid` box named `ezfs-pixels-1` holds eight bytes for each frame: the start of the SHA-256 of its pixels before the encoder.
Two frames with the same eight bytes were the same to the last bit. A [comparison](../comparisons/README.md#a-flight) uses this.
[read.rs](src/read.rs) reads such a file. It reads no other MP4 files.
