# SAS datasets from pandas

These `.sas7bdat` files and their expected values (`test_sas7bdat_1.csv`,
`test_sas7bdat_2.csv`, `datetime.csv`) are copied unchanged from pandas'
test data (`pandas/tests/io/sas/data`, https://github.com/pandas-dev/pandas).
They were written by SAS and cover what haven cannot write:

| Files | Layout | Compression |
|---|---|---|
| test1, test2, test3 | 32-bit, little-endian (Windows) | none, RLE, RDC |
| test4, test5, test6 | 64-bit, little-endian (Windows) | none, RLE, RDC |
| test7, test8, test9 | 64-bit, little-endian (Unix) | none, RDC, RLE |
| test10, test11, test12 | 64-bit, big-endian (Unix) | none, RDC, RLE |
| test13, test14, test15 | 64-bit, big-endian (Unix) | none, RDC, RLE |
| test16 | 64-bit, little-endian | none; UTF-8 text in a Latin-1 file |
| datetime | 32-bit, little-endian | none; dates and datetimes at the limits |
| airline | 32-bit, little-endian, SAS 9.0 | none |
| zero_rows, zero_variables | 64-bit, little-endian | none |

test1 to test15 hold the values in `test_sas7bdat_1.csv`, test16 those in
`test_sas7bdat_2.csv`.

pandas is distributed under the BSD 3-Clause License:

BSD 3-Clause License

Copyright (c) 2008-2011, AQR Capital Management, LLC, Lambda Foundry, Inc. and PyData Development Team
All rights reserved.

Copyright (c) 2011-2026, Open source contributors.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

* Neither the name of the copyright holder nor the names of its
  contributors may be used to endorse or promote products derived from
  this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
