# Farbfeld image reading

Reader opens `.ff` Farbfeld images from the Library and as pages in supported
comic archives. The pinned `image` crate decodes the format's 16-bit RGBA
samples; Reader presents them as grayscale pages and composites transparency
onto white to match its Kindle display surface.

Input files use the existing 16 MiB raster limit. The decoder also receives
explicit width and height limits, a pixel-count check, and a decoded-allocation
cap before pixels are materialized. Farbfeld is enabled through the existing
`image` dependency and adds no new crate dependency. Animation and metadata are
not applicable to the format.

Malformed headers, truncated pixel data, oversized dimensions and allocation
requests outside the raster bounds are rejected by the bounded image path.
