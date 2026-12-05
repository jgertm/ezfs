//! Compare the packed application with and without near habitat meshes.
use std::{env, fs, path::Path};

#[test]
fn hillside_marsh_and_urban_hedges() {
    let out = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[]).unwrap();
    let mut chrome =
        browser::Chrome::launch(640, 400, browser::Renderer::of_test().unwrap()).unwrap();
    // Keep the index's offsets, the trees, and the baked land tiles intact.
    chrome.before_every_page(r#"
        if (location.hash === '#omit-habitat-clumps') {
            const fetchAsset = window.fetch.bind(window);
            window.fetch = async (resource, ...args) => {
                const response = await fetchAsset(resource, ...args);
                // The list's pages (landmark/src/index.rs, "The pages").
                if (String(resource).startsWith('/assets/landmarks/landmarks_pages/') && response.ok) {
                    const index = await response.json();
                    for (const entry of index.landmarks) {
                        if (entry.levels[0]?.path.startsWith('assets/landmarks/ground_vegetation/')) {
                            entry.thickness = 0;
                        }
                    }
                    return new Response(JSON.stringify(index));
                }
                return response;
            };
        }
    "#).unwrap();
    let base =
        "?paused&bare&hide-aircraft&date=2026-09-18&time=22:00&camera=cockpit&still&pixels=640x400";
    let views = [
        (
            "montara",
            "&lat=37.5557&lon=-122.4878&heading=28&agl=120&pitch=-24",
        ),
        (
            "bair-island",
            "&lat=37.527&lon=-122.214&heading=40&agl=32&pitch=-19",
        ),
        (
            "san-francisco-hedges",
            "&lat=37.77899&lon=-122.42093&heading=10&agl=42&pitch=-76",
        ),
    ];
    let mut reference = Vec::new();
    for (suffix, toggle) in [("land-color", "#omit-habitat-clumps"), ("clumps", "")] {
        for (i, (name, view)) in views.into_iter().enumerate() {
            let query = format!("{base}{view}");
            let shot = if i == 0 {
                chrome.open("about:blank").unwrap();
                gallery::draw(&mut chrome, &server, &format!("{query}{toggle}"))
            } else {
                gallery::draw_next(&mut chrome, &server, &query)
            }
            .unwrap();
            fs::write(
                Path::new(&out).join(format!("{name}-{suffix}.png")),
                &shot.png,
            )
            .unwrap();
            println!(
                "{name} {suffix}: {} triangles, {} draws, {} shadow triangles, {} MiB",
                shot.counts.triangles(),
                shot.counts.draw_calls(),
                shot.counts.shadow_triangles(),
                shot.counts.memory_mib
            );
            if toggle.is_empty() {
                let (triangles, png) = &reference[i];
                assert!(
                    shot.counts.triangles() > *triangles && shot.png != *png,
                    "missing visible clumps at {name}"
                );
            } else {
                reference.push((shot.counts.triangles(), shot.png));
            }
        }
    }
}
