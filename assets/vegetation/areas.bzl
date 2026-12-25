"""The areas whose trees a survey gives: `areas/<name>.json`."""

# The map extract and the lidar of each area.
SURVEYED_AREAS = {
    "arboretum": ("//assets/landmarks:arboretum_map", "@noaa_lidar//:sclara_2020_arboretum"),
    "cactus_garden": ("//assets/landmarks:arboretum_map", "@noaa_lidar//:sclara_2020_arboretum"),
}
