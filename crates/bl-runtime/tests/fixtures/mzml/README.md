# mzML fixtures

| File | Written by | Covers |
|---|---|---|
| `tiny.pwiz.1.1.mzML` | ProteoWizard (its example file, copied unchanged) | indexed mzML, shared parameter groups, MS1/MS2, an empty spectrum, a non-Thermo native ID, two chromatograms |
| `psims.mzML` | psims (`make_fixtures.py`) | zlib with 64-bit m/z and 32-bit intensities, each MS-Numpress codec (linear, pic, slof), both polarities, HCD and CID precursors, TIC and SRM chromatograms, times in minutes |
| `combos.mzML`, `combos.mzML.gz` | templates in `make_fixtures.py`, arrays encoded by pynumpress and zlib | MS-Numpress followed by zlib, a 32-bit integer array, a non-standard array, parameter groups for spectra and arrays, two activations, times in minutes |
| `reference.json` | pyteomics | what an independent reader finds in each file above |

`tiny.pwiz.1.1.mzML` comes from ProteoWizard
(https://github.com/ProteoWizard/pwiz, `example_data/`), which is distributed
under the Apache License, Version 2.0 (`LICENSE-Apache-2.0.txt`).
