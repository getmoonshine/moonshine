# Shaders from Amer 6.0.4

Work Copyright (C) 2026 Moriz Brasco (AMER, https://github.com/MorizBrasco/amer), GPL-3.0-or-later, of
larpcity/larp contributors before him. Taken unchanged but for the graphics programs' root constants, which add the host's zero on NVIDIA
(marked in the files). Built into `shader-replace/amer` and used only with `LARP_AMER=1`: a test.

Three car paints take two constant blocks through `b128` and `b129`: Amer binds them with packed row shifts, we bind them aligned (`.cbvs`), so
the shifts are 0 here. The other programs of that kind (shadow classification) are left out.
