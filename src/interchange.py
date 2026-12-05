"""Read user-selected fixture definitions and patches into a small interchange record."""
import csv
import io
import json
import math
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET

def xml(data):
    if len(data) > 20_000_000:
        raise ValueError("The XML document exceeds the import limit.")
    root = ET.fromstring(data)
    for node in root.iter():
        node.tag = node.tag.rsplit("}", 1)[-1]
    return root

def entry(archive, name):
    member = archive.getinfo(name)
    if member.file_size > 32_000_000:
        raise ValueError("An archive entry exceeds the import limit.")
    return archive.read(member)

def attr(name):
    n = re.sub(r"[^a-z0-9]", "", str(name).lower())
    for aliases, dest in [
        (("panfine", "finepan"), "panFine"), (("tiltfine", "finetilt"), "tiltFine"),
        (("coloraddr", "red"), "red"), (("coloraddg", "green"), "green"), (("coloraddb", "blue"), "blue"),
        (("coloraddw", "white"), "white"), (("coloradda", "amber"), "amber"), (("coloradduv", "uv", "ultraviolet"), "uv"),
        (("colorsubc", "cyan"), "cyan"), (("colorsubm", "magenta"), "magenta"), (("colorsuby", "yellow"), "yellow"),
        (("dimmer", "intensity", "master"), "dimmer"), (("pantilt", "ptspeed"), "speed"),
        (("pan",), "pan"), (("tilt",), "tilt"), (("strobe", "shutter"), "strobe"),
        (("goborotation","goborotate","gobo1posrotate","gobo1rotate","gobo1rotation"), "goboRotation"),
        (("prismrotation","prismrotate","prism1posrotate","prism1rotate","prism1rotation"), "prismRotation"),
        (("colorwheel","colourwheel"), "colorWheel"), (("zoom",), "zoom"), (("gobo",), "gobo"), (("prism",), "prism"), (("frost",), "frost"), (("focus",), "focus")]:
        if any(n.startswith(k) or n.endswith(k) for k in aliases):
            return dest
    return "unused"

EFFECT_TYPES = [("laser", "Laser"), ("flame", "Flame machine"), ("co2", "CO2 jet"), ("confetti", "Confetti"), ("pyro", "Flame machine"),
    ("hazer", "Hazer"), ("haze", "Hazer"), ("smoke", "Fog machine"), ("fog", "Fog machine")]
LIGHT_TYPES = ("moving head", "scanner", "color changer", "colour changer", "dimmer", "strobe", "blinder", "led bar", "pixel bar",
    "matrix", "par", "wash", "spot", "beam", "barrel scanner", "light")

def effect_kind(text):
    t = str(text).lower()
    if re.search(r"spark(?!le)", t):
        return "Spark machine"
    return next((kind for key, kind in EFFECT_TYPES if key in t), None)

def profile(name, channels, types=None, labels=None):
    """types: the fixture's declared type(s) (QXF <Type>, OFL categories); None when the format has none (GDTF).
    labels: the original channel names, kept so laser/pyro channels stay recognisable."""
    if not 1 <= len(channels) <= 512:
        raise ValueError("A profile must use between 1 and 512 addresses.")
    kind = "Moving head" if "pan" in channels else "Pixel bar" if channels.count("red") > 1 else "Wash" if "red" in channels else "Spot"
    known = False
    for t in types or []:
        found = effect_kind(t)
        if found:
            kind, known = found, True
            break
        if any(word in str(t).lower() for word in LIGHT_TYPES):
            known = True
    out = dict(name=name, kind=kind, channels=channels, pan=540, tilt=270)
    if labels and len(labels) == len(channels):
        out["labels"] = [str(l) for l in labels]
    # Unknown type with channels the importer cannot name: they may be laser or pyro controls.
    if not known and "unused" in channels:
        out["unverified"] = True
    return out

def gdtf(data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        key = next((k for k in z.namelist() if k.lower().endswith("description.xml")), None)
        if not key:
            raise ValueError("The GDTF description is missing.")
        root = xml(entry(z, key))
    fixture = root.find(".//FixtureType")
    if fixture is None:
        raise ValueError("The fixture type is missing.")
    out = {}
    for mode in fixture.findall(".//DMXMode"):
        tracks, names = {}, {}
        for c in mode.findall(".//DMXChannel"):
            offsets = [int(x) for x in re.findall(r"\d+", c.get("Offset", ""))]
            if not offsets:
                continue
            if max(offsets) > 512 or min(offsets) < 1:
                raise ValueError("The mode exceeds one universe.")
            logical = c.find("LogicalChannel")
            raw = logical.get("Attribute", "") if logical is not None else c.get("InitialFunction", "")
            key = attr(raw)
            for i, off in enumerate(offsets):
                tracks[off] = key if i == 0 else key+"Fine" if i == 1 and key in ("pan","tilt") else "unused"
                names[off] = raw
        if tracks:
            label=mode.get("Name","Mode")
            n = max(tracks)
            out[label] = profile(fixture.get("Name","Fixture")+" · "+label,[tracks.get(i,"unused") for i in range(1,n+1)],
                labels=[names.get(i,"") for i in range(1,n+1)])
    return out

def point(x=0,y=0,z=0):
    return dict(x=float(x), y=float(y), z=float(z))

def read(path):
    if path.stat().st_size > 96_000_000:
        raise ValueError("The import exceeds the 96 MB limit.")
    ext = path.suffix.lower()
    fixtures, profiles, raw_profiles = [], [], []
    if ext == ".gdtf":
        profiles = list(gdtf(path.read_bytes()).values())
    elif ext == ".qxf":
        root = xml(path.read_bytes())
        name = root.findtext("Model") or path.stem
        types = [root.findtext("Type") or ""]
        channels = {}
        for c in root.findall("Channel"):
            name_attr = c.get("Name","")
            group=c.find("Group"); color = c.findtext("Colour") or ""
            a=attr(color or name_attr)
            if a=="unused" and group is not None:
                a=attr(group.text or "")
            if group is not None and group.get("Byte") == "1" and a in ("pan","tilt"):
                a += "Fine"
            channels[name_attr]=a
        for m in root.findall("Mode"):
            seq = {int(c.get("Number","0")):channels.get(c.text,"unused") for c in m.findall("Channel")}
            if seq and 0<=min(seq)<=max(seq)<512:
                profiles.append(profile(name+" · "+m.get("Name","Mode"),[seq.get(i,"unused") for i in range(max(seq)+1)],
                    types=types, labels=[m.findtext("Channel[@Number='%d']" % i) or "" for i in range(max(seq)+1)]))
    elif ext == ".json":
        d=json.loads(path.read_text())
        if isinstance(d,dict) and "modes" in d:
            for mode in d["modes"]:
                if not isinstance(mode,dict): continue
                channels=[];names=[]
                for name in mode.get("channels",[]):
                    if isinstance(name,dict):
                        raise ValueError("This fixture uses a matrix template. Import an expanded GDTF mode.")
                    ch=d.get("availableChannels",{}).get(name,{})
                    cap=ch.get("capability",{}) or (ch.get("capabilities") or [{}])[0]
                    a=attr(name)
                    if a=="unused": a=attr(cap.get("color") or cap.get("type",""))
                    channels.append(a);names.append(str(name))
                profiles.append(profile(d.get("name",path.stem)+" · "+mode.get("name","Mode"),channels,types=d.get("categories") or [],labels=names))
        else:
            for p in d if isinstance(d,list) else [d]:
                channels=[]
                for item in p["channels"]:
                    channel=dict(item) if isinstance(item,dict) else {"attr":item}
                    original=channel.get("attr","")
                    mapped=attr(original)
                    if original not in ("gobo2","prism2") and mapped!="unused":
                        channel["attr"]=mapped
                    channels.append(channel)
                raw_profiles.append(dict(p,channels=channels))
    elif ext == ".csv":
        for row in csv.DictReader(path.read_text(encoding="utf-8-sig").splitlines()):
            p=profile(row["Profile"],row["Channels"].split(),types=[row["Kind"]]);p["kind"]=row["Kind"];p.pop("unverified",None)
            if p not in profiles: profiles.append(p)
            fixtures.append((row["Name"],profiles.index(p),int(row["Universe"]),int(row["Address"]),point(row["X"],row["Y"],row["Z"]),point(*[row.get("Rotation"+axis,0) for axis in "XYZ"])))
    elif ext == ".mvr":
        with zipfile.ZipFile(path) as z:
            root=xml(entry(z,"GeneralSceneDescription.xml"))
            modes={}
            for f in root.findall(".//Fixture"):
                key=f.findtext("GDTFSpec","");mode=f.findtext("GDTFMode","")
                if key not in z.namelist():
                    raise ValueError("A fixture definition is missing from the MVR: "+key)
                if key not in modes: modes[key]=gdtf(entry(z,key))
                p=modes[key].get(mode)
                if p is None: raise ValueError("Missing fixture mode: "+mode)
                if p not in profiles: profiles.append(p)
                address=int(f.findtext(".//Address","1"))-1
                parts=re.findall(r"[-+]?(?:\d*\.)?\d+(?:[eE][-+]?\d+)?",f.findtext("Matrix",""))
                origin=point();rot=point()
                if len(parts)==12:
                    a=list(map(float,parts));origin=point(a[9]/1000,a[11]/1000,-a[10]/1000)
                    rot=point(math.degrees(math.atan2(a[5],a[8])),math.degrees(math.atan2(a[1],a[0])),-math.degrees(math.asin(max(-1,min(1,-a[2])))))
                fixtures.append((f.get("name","Fixture"),profiles.index(p),address//512+1,address%512+1,origin,rot))
    else:
        raise ValueError("Choose a GDTF, QXF, OFL JSON, MVR or exported CSV file.")
    return dict(profiles=profiles,fixtures=fixtures,raw_profiles=raw_profiles)

if __name__ == "__main__":
    try:
        print(json.dumps(read(Path(sys.argv[1])),allow_nan=False))
    except (OSError,ValueError,KeyError,TypeError,ET.ParseError,zipfile.BadZipFile) as error:
        sys.exit(str(error))

