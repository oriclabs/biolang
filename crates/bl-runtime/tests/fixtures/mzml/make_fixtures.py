"""Writes the mzML files that mzml_tests.rs reads, and what pyteomics reads
back from every fixture here (reference.json).

The files are written by psims, and by templates for what psims does not
write, with arrays encoded by pynumpress (the reference MS-Numpress codec)
and zlib. The expected values come from pyteomics, an independent reader.

    python -m venv venv && venv/Scripts/pip install psims pyteomics pynumpress lxml numpy
    venv/Scripts/python make_fixtures.py     # psims 1.4, pyteomics 5.0, pynumpress 0.1.5

tiny.pwiz.1.1.mzML is ProteoWizard's example, copied unchanged (Apache-2.0,
see README.md).
"""

import base64
import gzip
import json
import re
import zlib

import numpy as np
import pynumpress
from psims.mzml.writer import MzMLWriter
from pyteomics import mzml

rng = np.random.default_rng(20261207)


def peaks(n, low, high):
    mz = np.sort(rng.uniform(low, high, n))
    intensity = rng.gamma(2.0, 5000.0, n).round(1)
    return mz, intensity


# --- psims.mzML: one spectrum per numpress codec, MS1 and MS2, both
# polarities, and two chromatograms.
spectra = []
with MzMLWriter(open("psims.mzML", "wb"), close=True) as out:
    out.controlled_vocabularies()
    out.file_description(["MS1 spectrum", "MSn spectrum"])
    out.software_list([{"id": "psims-writer", "version": "1", "params": ["python-psims"]}])
    source = out.Source(1, ["electrospray ionization", "electrospray inlet"])
    analyzer = out.Analyzer(2, ["orbitrap"])
    detector = out.Detector(3, ["inductive detector"])
    config = out.InstrumentConfiguration(
        id="IC1", component_list=[source, analyzer, detector], params=["Q Exactive"])
    out.instrument_configuration_list([config])
    out.data_processing_list([out.DataProcessing(
        [out.ProcessingMethod(order=1, software_reference="psims-writer",
                              params=["Conversion to mzML"])], id="DP1")])
    with out.run(id="fixture"):
        with out.spectrum_list(count=4):
            mz, inten = peaks(40, 300.0, 1500.0)
            out.write_spectrum(
                mz, inten, id="controllerType=0 controllerNumber=1 scan=1",
                centroided=False, polarity="positive scan", scan_start_time=1.0,
                params=[{"ms level": 1}, "MS1 spectrum",
                        {"total ion current": float(inten.sum())},
                        {"base peak m/z": float(mz[inten.argmax()])},
                        {"base peak intensity": float(inten.max())},
                        {"filter string": "FTMS + p ESI Full ms [300.0000-1500.0000]"}],
                encoding={"m/z array": 64, "intensity array": 32}, compression="zlib")
            mz, inten = peaks(25, 100.0, 900.0)
            out.write_spectrum(
                mz, inten, id="controllerType=0 controllerNumber=1 scan=2",
                centroided=True, polarity="positive scan", scan_start_time=1.25,
                params=[{"ms level": 2}, "MSn spectrum"],
                precursor_information={
                    "mz": 445.3466, "intensity": 120345.5, "charge": 2,
                    "scan_id": "controllerType=0 controllerNumber=1 scan=1",
                    "activation": ["beam-type collision-induced dissociation",
                                   {"collision energy": 30.0}],
                    "isolation_window": [1.0, 445.3466, 1.5]},
                encoding=64, compression="MS-Numpress linear prediction compression")
            mz, inten = peaks(20, 100.0, 700.0)
            out.write_spectrum(
                mz.round(0), inten.round(0), id="controllerType=0 controllerNumber=1 scan=3",
                centroided=True, polarity="negative scan", scan_start_time=1.5,
                params=[{"ms level": 2}, "MSn spectrum"],
                precursor_information={
                    "mz": 512.25, "scan_id": "controllerType=0 controllerNumber=1 scan=1",
                    "activation": ["collision-induced dissociation", {"collision energy": 35.0}]},
                encoding=64, compression="MS-Numpress positive integer compression")
            mz, inten = peaks(30, 200.0, 1200.0)
            out.write_spectrum(
                mz, inten, id="controllerType=0 controllerNumber=1 scan=4",
                centroided=True, polarity="negative scan", scan_start_time=1.75,
                params=[{"ms level": 1}, "MS1 spectrum"],
                encoding=64, compression="MS-Numpress short logged float compression")
        with out.chromatogram_list(count=2):
            times = np.array([1.0, 1.25, 1.5, 1.75])  # minutes, psims' default
            out.write_chromatogram(times, np.array([5.0e6, 2.5e5, 1.25e5, 4.0e6]), id="TIC",
                                   chromatogram_type="total ion current chromatogram")
            out.write_chromatogram(
                times, np.array([10.0, 2000.0, 35000.0, 1200.0]),
                id="SRM SIC Q1=445.35 Q3=227.18",
                chromatogram_type="selected reaction monitoring chromatogram",
                compression="none")


# --- combos.mzML: what msconvert writes and psims does not: numpress
# followed by zlib, integer arrays, a
# non-standard array, times in minutes, and shared parameter groups.
def array_xml(values, terms, kind, extra=""):
    data = base64.b64encode(values).decode()
    params = "".join(
        f'<cvParam cvRef="MS" accession="{a}" name="{n}" value=""/>' for a, n in terms)
    return (f'<binaryDataArray encodedLength="{len(data)}">{params}{kind}{extra}'
            f'<binary>{data}</binary></binaryDataArray>')


MZ = '<cvParam cvRef="MS" accession="MS:1000514" name="m/z array" value="" unitCvRef="MS" unitAccession="MS:1000040" unitName="m/z"/>'
INTENSITY = '<cvParam cvRef="MS" accession="MS:1000515" name="intensity array" value="" unitCvRef="MS" unitAccession="MS:1000131" unitName="number of counts"/>'
F64 = ("MS:1000523", "64-bit float")
I32 = ("MS:1000519", "32-bit integer")
ZLIB = ("MS:1000574", "zlib compression")

mz1, in1 = peaks(15, 150.0, 950.0)
lin = pynumpress.encode_linear(mz1, pynumpress.optimal_linear_fixed_point(mz1)).tobytes()
slof = pynumpress.encode_slof(in1, pynumpress.optimal_slof_fixed_point(in1)).tobytes()
mz2, in2 = peaks(12, 150.0, 950.0)
in2 = in2.round(0)
pic = pynumpress.encode_pic(in2).tobytes()
lin2 = pynumpress.encode_linear(mz2, pynumpress.optimal_linear_fixed_point(mz2)).tobytes()
charges = np.array([1, 2, 2, 3, 1, 0, 2, 4, 1, 1, 2, 3], dtype="<i4")
mobility = np.linspace(0.75, 1.35, 12).astype("<f8")

spectrum1 = (
    '<spectrum index="0" id="scan=101" defaultArrayLength="15">'
    '<referenceableParamGroupRef ref="MS1"/>'
    '<scanList count="1"><cvParam cvRef="MS" accession="MS:1000795" name="no combination" value=""/>'
    '<scan><cvParam cvRef="MS" accession="MS:1000016" name="scan start time" value="1.5" unitCvRef="UO" unitAccession="UO:0000031" unitName="minute"/>'
    '<cvParam cvRef="MS" accession="MS:1000927" name="ion injection time" value="12.5" unitCvRef="UO" unitAccession="UO:0000028" unitName="millisecond"/>'
    '<scanWindowList count="1"><scanWindow>'
    '<cvParam cvRef="MS" accession="MS:1000501" name="scan window lower limit" value="150" unitCvRef="MS" unitAccession="MS:1000040" unitName="m/z"/>'
    '<cvParam cvRef="MS" accession="MS:1000500" name="scan window upper limit" value="950" unitCvRef="MS" unitAccession="MS:1000040" unitName="m/z"/>'
    '</scanWindow></scanWindowList></scan></scanList>'
    '<binaryDataArrayList count="2">'
    + array_xml(lin, [("MS:1002746", "MS-Numpress linear prediction compression followed by zlib compression")],
                MZ, '<referenceableParamGroupRef ref="F64"/>').replace(
                    base64.b64encode(lin).decode(), base64.b64encode(zlib.compress(lin)).decode())
    + array_xml(zlib.compress(slof), [("MS:1002748", "MS-Numpress short logged float compression followed by zlib compression")],
                INTENSITY, '<referenceableParamGroupRef ref="F64"/>')
    + '</binaryDataArrayList></spectrum>')
spectrum2 = (
    '<spectrum index="1" id="scan=102" defaultArrayLength="12">'
    '<cvParam cvRef="MS" accession="MS:1000511" name="ms level" value="2"/>'
    '<cvParam cvRef="MS" accession="MS:1000580" name="MSn spectrum" value=""/>'
    '<cvParam cvRef="MS" accession="MS:1000127" name="centroid spectrum" value=""/>'
    '<scanList count="1"><scan><cvParam cvRef="MS" accession="MS:1000016" name="scan start time" value="1.55" unitCvRef="UO" unitAccession="UO:0000031" unitName="minute"/></scan></scanList>'
    '<precursorList count="1"><precursor spectrumRef="scan=101">'
    '<isolationWindow><cvParam cvRef="MS" accession="MS:1000827" name="isolation window target m/z" value="600.5" unitCvRef="MS" unitAccession="MS:1000040" unitName="m/z"/></isolationWindow>'
    '<selectedIonList count="1"><selectedIon><cvParam cvRef="MS" accession="MS:1000744" name="selected ion m/z" value="600.51" unitCvRef="MS" unitAccession="MS:1000040" unitName="m/z"/>'
    '<cvParam cvRef="MS" accession="MS:1000041" name="charge state" value="3"/></selectedIon></selectedIonList>'
    '<activation><cvParam cvRef="MS" accession="MS:1000598" name="electron transfer dissociation" value=""/>'
    '<cvParam cvRef="MS" accession="MS:1000422" name="beam-type collision-induced dissociation" value=""/></activation>'
    '</precursor></precursorList>'
    '<binaryDataArrayList count="4">'
    + array_xml(zlib.compress(lin2), [("MS:1002746", "MS-Numpress linear prediction compression followed by zlib compression")], MZ,
                '<referenceableParamGroupRef ref="F64"/>')
    + array_xml(zlib.compress(pic), [("MS:1002747", "MS-Numpress positive integer compression followed by zlib compression")],
                INTENSITY, '<referenceableParamGroupRef ref="F64"/>')
    + array_xml(charges.tobytes(), [I32, ("MS:1000576", "no compression")],
                '<cvParam cvRef="MS" accession="MS:1000516" name="charge array" value=""/>')
    + array_xml(zlib.compress(mobility.tobytes()), [F64, ZLIB],
                '<cvParam cvRef="MS" accession="MS:1000786" name="non-standard data array" value="ion mobility"/>')
    + '</binaryDataArrayList></spectrum>')

combos = f"""<?xml version="1.0" encoding="utf-8"?>
<mzML xmlns="http://psi.hupo.org/ms/mzml" version="1.1.0">
<cvList count="2"><cv id="MS" fullName="PSI-MS" URI="https://raw.githubusercontent.com/HUPO-PSI/psi-ms-CV/master/psi-ms.obo"/><cv id="UO" fullName="Unit Ontology" URI="http://ontologies.berkeleybop.org/uo.obo"/></cvList>
<fileDescription><fileContent><cvParam cvRef="MS" accession="MS:1000579" name="MS1 spectrum" value=""/></fileContent></fileDescription>
<referenceableParamGroupList count="2">
<referenceableParamGroup id="MS1"><cvParam cvRef="MS" accession="MS:1000511" name="ms level" value="1"/><cvParam cvRef="MS" accession="MS:1000579" name="MS1 spectrum" value=""/><cvParam cvRef="MS" accession="MS:1000130" name="positive scan" value=""/><cvParam cvRef="MS" accession="MS:1000128" name="profile spectrum" value=""/></referenceableParamGroup>
<referenceableParamGroup id="F64"><cvParam cvRef="MS" accession="MS:1000523" name="64-bit float" value=""/></referenceableParamGroup>
</referenceableParamGroupList>
<softwareList count="1"><software id="template" version="1"><cvParam cvRef="MS" accession="MS:1000799" name="custom unreleased software tool" value="make_fixtures.py"/></software></softwareList>
<instrumentConfigurationList count="1"><instrumentConfiguration id="IC1"><cvParam cvRef="MS" accession="MS:1000031" name="instrument model" value=""/></instrumentConfiguration></instrumentConfigurationList>
<dataProcessingList count="1"><dataProcessing id="DP1"><processingMethod order="1" softwareRef="template"><cvParam cvRef="MS" accession="MS:1000544" name="Conversion to mzML" value=""/></processingMethod></dataProcessing></dataProcessingList>
<run id="combos" defaultInstrumentConfigurationRef="IC1">
<spectrumList count="2" defaultDataProcessingRef="DP1">
{spectrum1}
{spectrum2}
</spectrumList>
</run>
</mzML>
"""
with open("combos.mzML", "w", encoding="utf-8", newline="\n") as f:
    f.write(combos)
with open("combos.mzML", "rb") as f, gzip.GzipFile("combos.mzML.gz", "wb", mtime=0) as g:
    g.write(f.read())


# --- What pyteomics reads back.
def first(d, *keys):
    for k in keys:
        if isinstance(d, dict) and k in d:
            d = d[k]
        else:
            return None
    return d


def seconds(value):
    if value is None:
        return None
    unit = getattr(value, "unit_info", None)
    return float(value) * (60.0 if unit == "minute" else 1.0)


def floats(a):
    return [float(x) for x in a]


reference = {}
for name in ["psims.mzML", "combos.mzML", "tiny.pwiz.1.1.mzML"]:
    entries = []
    with mzml.MzML(name, decode_binary=True) as reader:
        for s in reader:
            scan = first(s, "scanList", "scan")
            scan = scan[0] if scan else {}
            precursor = first(s, "precursorList", "precursor")
            precursor = precursor[0] if precursor else {}
            ion = first(precursor, "selectedIonList", "selectedIon")
            ion = ion[0] if ion else {}
            arrays = {k: floats(v) for k, v in s.items() if k.endswith(" array")}
            entries.append({
                "index": s["index"], "id": s["id"], "ms_level": s.get("ms level"),
                "rt": seconds(scan.get("scan start time")),
                "precursor_mz": ion.get("selected ion m/z"),
                "precursor_charge": ion.get("charge state"),
                "arrays": arrays,
            })
    # pyteomics gives chromatogram times without their unit; take it from
    # the file.
    with open(name, encoding="latin-1") as f:
        text = f.read()
    units = re.findall(r'accession="MS:1000595"[^>]*unitName="(\w+)"', text)
    chromatograms = []
    with mzml.MzML(name, decode_binary=True) as reader:
        for c, unit in zip(reader.iterfind("chromatogram"), units):
            scale = 60.0 if unit == "minute" else 1.0
            chromatograms.append({
                "id": c["id"],
                "time": [float(t) * scale for t in c["time array"]],
                "intensity": floats(c["intensity array"]),
            })
    reference[name] = {"spectra": entries, "chromatograms": chromatograms}

with open("reference.json", "w", encoding="utf-8", newline="\n") as f:
    json.dump(reference, f, indent=1, ensure_ascii=False)
    f.write("\n")
