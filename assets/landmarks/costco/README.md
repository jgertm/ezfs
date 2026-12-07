# Bay Area Costco warehouses

The [inventory](inventory.json) lists the warehouses and business centres in the nine Bay Area counties.
Each record gives the official identifier, address, source, footprint, and ownership data.
Use the inventory for site counts and individual locations.

Most footprints use OpenStreetMap ways. The records preserve source identifiers, versions, timestamps, and outlines.
The project distributes the editable derived geometry under ODbL 1.0. [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright)

Vallejo uses a provisional planning outline. Its registration uses three corners of OpenStreetMap parcel 121199345.
The permit and the plan give different floor areas. The model has no final as-built survey.
The official relocation identifies the modelled site. [Fairview environmental report, figure 2](https://files.ceqanet.lci.ca.gov/90230-2/attachment/Kjx9IAKr2lx2bzN-zk0BOPEJAnwafai23zXwR5syHPZ6ipwjumdX3Ix-KPFJfLIsSbG1uLnOiK2UxkDM0) · [Costco relocation notice](https://www.costco.com/f/-/new-opening-vallejo)

## Model limits

A mapped height takes precedence. Otherwise the model uses a representative height of 10.5 m.
The entrance follows a mapped entrance or the facade nearest surface parking.
The facade sign uses original vector strokes. Its size and placement do not reproduce a survey of each installation.
The sign disappears as a unit at the coarsest level. The building keeps its source footprint at all three levels.

## Update the inventory

1. Compare regional addresses and identifiers with the official locator in the inventory.
2. Verify the closed footprint against the shop position.
3. Record the source version and its terms.
4. Update geometry and regional ownership together when a site moves.
5. Run `bazelisk test //assets/landmarks:costco_test //assets/buildings:costco_test`.
6. Inspect the Richmond, Newark, Business Center, Vallejo, and logo gallery scenes.

Replace the provisional Vallejo outline when an appropriately licensed as-built source is available.
