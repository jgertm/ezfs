"""What the hermetic Blender is made of: plain data, read by repo.bzl.

To move the pin, change `BLENDER_VERSION` and the archive hashes (the
release directory on download.blender.org carries a `.sha256` file).

The official Linux build links against a handful of X11 and OpenGL client
libraries even when it runs headless. They are not part of the Blender
archive and are not installed on every machine (NixOS has none of them), so
they are pinned here as Debian packages from snapshot.debian.org, whose
URLs never change. Nothing in them is executed for a headless run; they
only have to be present for the dynamic linker.
"""

BLENDER_VERSION = "4.5.16"

# Keyed by "<os>-<arch>" as repo.bzl derives it from the host.
BLENDER_ARCHIVES = {
    "linux-x86_64": {
        # The second address is the copy in the release mirror, named for
        # the first. Upload the new archive there when the pin moves.
        "urls": [
            "https://download.blender.org/release/Blender4.5/blender-4.5.16-linux-x64.tar.xz",
            "https://github.com/jgertm/ezfs/releases/download/mirror/https%2B3A%2B2F%2B2Fdownload.blender.org%2B2Frelease%2B2FBlender4.5%2B2Fblender-4.5.16-linux-x64.tar.xz",
        ],
        "sha256": "23432b064977908beb1ab4b7f32f024e7331105c875c187dce002aff84b10c11",
        "strip_prefix": "blender-4.5.16-linux-x64",
        "executable": "blender",
        "system_libraries": "debian_trixie_amd64",
    },
    # A disk image, which macOS opens itself (repo.bzl). It needs no library
    # but the system's.
    "macos-aarch64": {
        "urls": ["https://download.blender.org/release/Blender4.5/blender-4.5.16-macos-arm64.dmg"],
        "sha256": "c5cd40979f30033bc55ca84fccd00f2c1ddebb1d2f41618f220ef1f596d8b0f6",
        "disk_image": "Blender.app",
        "executable": "Blender.app/Contents/MacOS/Blender",
    },
}

_DEBIAN_SNAPSHOT = "https://snapshot.debian.org/archive/debian/20261101T000000Z/"

def _deb(path, sha256):
    return {"url": _DEBIAN_SNAPSHOT + path, "sha256": sha256}

# Shared libraries the Blender executable needs from the system, and the
# directory inside the unpacked packages that holds them.
SYSTEM_LIBRARIES = {
    "debian_trixie_amd64": {
        "library_dir": "usr/lib/x86_64-linux-gnu",
        "packages": [
            _deb("pool/main/g/gcc-14/libgcc-s1_14.2.0-19_amd64.deb", "3c71917b490d1a17aed43196a2787a256ecf060526cdb20216a74bedc061b150"),
            _deb("pool/main/g/gcc-14/libstdc++6_14.2.0-19_amd64.deb", "ab1fa05837aa7a92aae748fd07a18a35f7d18bb4a71c4724fe2bbf0e32089de0"),
            _deb("pool/main/libb/libbsd/libbsd0_0.12.2-2_amd64.deb", "e5a85986fa6bec3307ab1bc860736b478b331882bc45e17675a7bdf88eecb43a"),
            _deb("pool/main/libg/libglvnd/libgl1_1.7.0-1+b2_amd64.deb", "87fa2f6e5abaed4ed385fac879c8dd735af719ee2300222d901793c66e041678"),
            _deb("pool/main/libg/libglvnd/libglvnd0_1.7.0-1+b2_amd64.deb", "887f74008166549ce9e100c906aa937e95d6e5ce1c8d86efe8c95fd953359b9c"),
            _deb("pool/main/libg/libglvnd/libglx0_1.7.0-1+b2_amd64.deb", "2721fdca0fe3bd963cb39482eabc253af52b88f4a7f6dbb69e475549daf5af3b"),
            _deb("pool/main/libi/libice/libice6_1.1.1-1_amd64.deb", "38185997162793b5dfb768644badc57852879784a2f9d83c6c4e47efa5e36698"),
            _deb("pool/main/libm/libmd/libmd0_1.1.0-2+b1_amd64.deb", "7244ec3839b61fac0c1884fe08aaa040f26e8f1f35f1f5d3482eacefd30d1b44"),
            _deb("pool/main/libs/libsm/libsm6_1.2.6-1_amd64.deb", "03038b3002e6f44322554e335d60d8ff87acfcf2e21c904b6866610a9913ee00"),
            _deb("pool/main/libx/libx11/libx11-6_1.8.12-1_amd64.deb", "b5a3fd3bf8c8fd0364bfb9bea00dcba7fc301229bd02dded084632d31f5b0fb3"),
            _deb("pool/main/libx/libxau/libxau6_1.0.11-1_amd64.deb", "689a9f0e0ba3e2c65431f864871e303ee904de69dd28abfc462663fae030227f"),
            _deb("pool/main/libx/libxcb/libxcb1_1.17.0-2+b1_amd64.deb", "5c222a72d11b866447da31693254f738430726e3e065a384e82687b2fd2f978b"),
            _deb("pool/main/libx/libxdmcp/libxdmcp6_1.1.5-1_amd64.deb", "0740dc760916b2008b45417a42a8fd7dd5de370fb57d31373f15034cda8acf0b"),
            _deb("pool/main/libx/libxext/libxext6_1.3.4-1+b3_amd64.deb", "fc618ec40465e5ce48622606299cb47833efc3fb235ba15543b81f850722f443"),
            _deb("pool/main/libx/libxfixes/libxfixes3_6.0.0-2+b4_amd64.deb", "3fdd95d86d8e9d63e11f52070935c8f9f912c36aa3b17338d969f7685f3ed4fb"),
            _deb("pool/main/libx/libxi/libxi6_1.8.2-1_amd64.deb", "093d0903f35bb7a9f6815180ee040e6951fecf9b66c128cd72f064710210606e"),
            _deb("pool/main/libx/libxkbcommon/libxkbcommon0_1.7.0-2_amd64.deb", "f75ee544f55acc6a271debfab3ea4ae0458afc89d81cfe1a71137e07d4895b86"),
            _deb("pool/main/libx/libxrender/libxrender1_0.9.12-1_amd64.deb", "9d042dfd5e613be1e02e6ddd0c5c4adef19c5eb08f6db838c2eba672c496dca4"),
            _deb("pool/main/u/util-linux/libuuid1_2.41.5-0+deb13u1_amd64.deb", "c1bf4c4c3ff48c57fabf93307dfb56996b60cfa33927afc4158b5db36fb2721e"),
        ],
    },
}
