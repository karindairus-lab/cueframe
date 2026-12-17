"""Read user-selected fixture definitions and patches into a small interchange record."""
import base64
import copy
import csv
import io
import json
import math
import re
import sys
import struct
import unicodedata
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
        # 16-bit fine channels (must precede coarse channels)
        (("panfine", "finepan"), "panFine"),
        (("tiltfine", "finetilt"), "tiltFine"),
        (("dimmerfine", "finedimmer", "intensityfine", "masterfine"), "dimmerFine"),
        (("redfine", "coloraddrfine", "finered"), "redFine"),
        (("greenfine", "coloraddgfine", "finegreen"), "greenFine"),
        (("bluefine", "coloraddbfine", "fineblue"), "blueFine"),
        (("cyanfine", "colorsubcfine", "finecyan"), "cyanFine"),
        (("magentafine", "colorsubmfine", "finemagenta"), "magentaFine"),
        (("yellowfine", "colorsubyfine", "fineyellow"), "yellowFine"),
        (("zoomfine", "finezoom"), "zoomFine"),
        (("focusfine", "finefocus"), "focusFine"),
        (("goborotationfine", "goborotatefine", "gobo1posrotatefine", "gobo1rotatefine", "gobo1rotationfine"), "goboRotationFine"),
        (("prismrotationfine", "prismrotatefine", "prism1posrotatefine", "prism1rotatefine", "prism1rotationfine"), "prismRotationFine"),
        # Framing shutters / blades (must precede generic shutter/strobe)
        (("shutterrot", "shutterrotation", "bladerot", "bladerotation", "shaperrot", "framingrot"), "bladeRot"),
        (("strobe",), "strobe"),
        (("blade1", "shutter1"), "blade1"),
        (("blade2", "shutter2"), "blade2"),
        (("blade3", "shutter3"), "blade3"),
        (("blade4", "shutter4"), "blade4"),
        (("shutter",), "strobe"),
        # Color & CTC/CTO
        (("coloraddr", "red"), "red"),
        (("coloraddg", "green"), "green"),
        (("coloraddb", "blue"), "blue"),
        (("coloraddw", "white"), "white"),
        (("coloradda", "amber"), "amber"),
        (("coloradduv", "uv", "ultraviolet"), "uv"),
        (("colorsubc", "cyan"), "cyan"),
        (("colorsubm", "magenta"), "magenta"),
        (("colorsuby", "yellow"), "yellow"),
        (("cto",), "cto"),
        (("ctb",), "ctb"),
        (("animationwheel", "animation1", "animation"), "animation"),
        (("ctc", "colortemperature", "colortemp"), "ctc"),
        # Core intensity, position, optics
        (("dimmer", "intensity", "master"), "dimmer"),
        (("pantilt", "ptspeed"), "speed"),
        (("pan",), "pan"),
        (("tilt",), "tilt"),
        (("goborotation", "goborotate", "gobo1posrotate", "gobo1rotate", "gobo1rotation"), "goboRotation"),
        (("prismrotation", "prismrotate", "prism1posrotate", "prism1rotate", "prism1rotation"), "prismRotation"),
        (("colorwheel", "colourwheel"), "colorWheel"),
        (("gobo2",), "gobo2"),
        (("gobo",), "gobo"),
        (("iris",), "iris"),
        (("zoom",), "zoom"),
        (("prism",), "prism"),
        (("frost",), "frost"),
        (("focus",), "focus"),
    ]:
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

_FINE_CAPABLE = {
    "pan", "tilt", "dimmer", "red", "green", "blue", "cyan", "magenta", "yellow",
    "zoom", "focus", "goboRotation", "prismRotation",
}
_MAX_GOBO_PNG_BYTES = 256 * 1024

_GDTF_GOBO_KEYWORDS = [
    ("open", "open"), ("empty", "open"), ("clear", "open"),
    ("star", "star"), ("heart", "heart"), ("triang", "triangle"),
    ("square", "squares"), ("box", "squares"), ("rect", "squares"),
    ("flower", "flower"), ("petal", "flower"), ("daisy", "flower"),
    ("ring", "ring"), ("circle", "ring"), ("donut", "ring"), ("cone", "ring"),
    ("dot", "dots"), ("bubble", "dots"), ("spot", "dots"), ("beam", "dots"),
    ("spiral", "spiral"), ("swirl", "spiral"), ("vortex", "spiral"),
    ("line", "lines"), ("bar", "lines"), ("grid", "lines"), ("stripe", "lines"),
    ("cross", "cross"), ("plus", "cross"), ("x-", "cross"),
    ("sun", "sun"), ("ray", "sun"), ("burst", "sun"),
    ("galaxy", "galaxy"), ("nebula", "galaxy"), ("cosmos", "galaxy"),
    ("leaf", "breakup"), ("leaves", "breakup"), ("breakup", "breakup"), ("foliage", "breakup"), ("tree", "breakup"),
]

def _dmx_word(raw, width):
    # GDTF DMXValue repeats the source bytes unless the suffix requests shifting.
    match = re.fullmatch(r"(\d+)(?:/([1-4])([sS]?))?", str(raw).strip())
    if not match:
        raise ValueError("Invalid GDTF DMX value " + str(raw))
    value, size, shift = match.groups()
    n = int(size or width)
    if int(value) >= 1 << (8*n):
        raise ValueError("GDTF value exceeds its byte count")
    data = int(value).to_bytes(n, "big")
    return int.from_bytes((data + (bytes(width) if shift else data))[:width], "big")

def _dmx_to_u8(raw, default=0):
    if raw is None:
        return default
    s = str(raw).strip().rstrip("sS")
    if not s:
        return default
    if "/" in s:
        val_s, bytes_s = s.split("/", 1)
        try:
            val = int(float(val_s))
            nbytes = max(1, int(bytes_s))
        except ValueError:
            return default
        if nbytes == 1:
            return max(0, min(255, val))
        return max(0, min(255, val >> ((nbytes - 1) * 8)))
    try:
        return max(0, min(255, int(float(s))))
    except ValueError:
        return default

def _opt_float(raw):
    if raw is None or str(raw).strip() == "":
        return None
    try:
        val = float(raw)
        return val if math.isfinite(val) else None
    except ValueError:
        return None

def _cie_xyy_to_rgb(color_str):
    if not color_str:
        return None
    parts = [p.strip() for p in str(color_str).split(",")]
    if len(parts) < 3:
        return None
    try:
        x, y, Y = float(parts[0]), float(parts[1]), float(parts[2])
    except ValueError:
        return None
    if not (math.isfinite(x) and math.isfinite(y) and math.isfinite(Y)):
        return None
    if y <= 1e-6:
        return [0, 0, 0]
    Yn = Y / 100.0 if Y > 1.0 else max(0.0, Y)
    X = (Yn / y) * x
    Z = (Yn / y) * max(0.0, 1.0 - x - y)
    rl = 3.2406 * X - 1.5372 * Yn - 0.4986 * Z
    gl = -0.9689 * X + 1.8758 * Yn + 0.0415 * Z
    bl = 0.0557 * X - 0.2040 * Yn + 1.0570 * Z
    rl, gl, bl = max(0.0, rl), max(0.0, gl), max(0.0, bl)
    peak = max(rl, gl, bl)
    if peak > 1.0:
        rl, gl, bl = rl / peak, gl / peak, bl / peak
    def gamma(c):
        return 12.92 * c if c <= 0.0031308 else 1.055 * (c ** (1.0 / 2.4)) - 0.055
    return [
        max(0, min(255, int(round(gamma(rl) * 255)))),
        max(0, min(255, int(round(gamma(gl) * 255)))),
        max(0, min(255, int(round(gamma(bl) * 255)))),
    ]

def _gdtf_gobo_id(name):
    low = str(name or "").strip().lower()
    if not low:
        return "dots"
    for kw, gid in _GDTF_GOBO_KEYWORDS:
        if kw in low:
            return gid
    return "dots"

def _load_gdtf_png(z, zip_map, media_name):
    if not media_name:
        return None
    stem = str(media_name).strip().replace("\\", "/").lstrip("/")
    if not stem:
        return None
    low = stem.lower()
    candidates = [
        f"wheels/{low}.png" if not low.endswith(".png") else f"wheels/{low}",
        low if low.endswith(".png") else f"{low}.png",
    ]
    for cand in candidates:
        member_name = zip_map.get(cand)
        if member_name:
            info = z.getinfo(member_name)
            if 0 < info.file_size <= _MAX_GOBO_PNG_BYTES:
                raw = z.read(info)
                return "data:image/png;base64," + base64.b64encode(raw).decode("ascii")
    return None

def _mode_breaks(fixture, mode):
    refs = {}
    for ref in fixture.findall(".//Geometries//GeometryReference"):
        for br in ref.findall("Break"):
            refs.setdefault(ref.get("Geometry"), []).append(
                (int(br.get("DMXBreak", "1")), int(br.get("DMXOffset", "1")) - 1))
    groups = {}
    for c in mode.findall(".//DMXChannel"):
        offsets = [int(x) for x in re.findall(r"\d+", c.get("Offset", ""))]
        if not offsets:
            continue
        if len(offsets) > 2:
            raise ValueError("This GDTF uses more than 16 bits per attribute.")
        raw_break = c.get("DMXBreak", "1")
        if raw_break == "Overwrite":
            addresses = refs.get(c.get("Geometry"), [])
            if not addresses:
                raise ValueError("Missing GeometryReference break for " + str(c.get("Geometry")))
        else:
            addresses = [(int(raw_break), 0)]
        for br, shift in addresses:
            if not 1 <= br <= 512 or not 0 <= shift < 512:
                raise ValueError("Invalid GDTF break or reference offset.")
            group = groups.setdefault(br, ET.Element("DMXMode", Name=mode.get("Name","Mode")))
            if len(group) >= 512:
                raise ValueError("Too many channels in a GDTF break.")
            channel = copy.deepcopy(c)
            channel.set("Offset", ",".join(str(x + shift) for x in offsets))
            group.append(channel)
    return sorted(groups.items())

def gdtf(data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        zip_map = {k.lower(): k for k in z.namelist()}
        key = next((k for k in z.namelist() if k.lower().endswith("description.xml")), None)
        if not key:
            raise ValueError("The GDTF description is missing.")
        root = xml(entry(z, key))
        fixture = root.find(".//FixtureType")
        if fixture is None:
            raise ValueError("The fixture type is missing.")

        # Parse <Wheels> + <Wheel> + <Slot> (CIE xyY -> sRGB & embedded gobo PNGs)
        wheels = {}
        missing_media = []
        for wh in fixture.findall(".//Wheels/Wheel"):
            wname = wh.get("Name", "")
            slots = []
            for sl in wh.findall("Slot"):
                rgb = _cie_xyy_to_rgb(sl.get("Color"))
                img = _load_gdtf_png(z, zip_map, sl.get("MediaFileName"))
                if sl.get("MediaFileName") and not img:
                    missing_media.append(sl.get("MediaFileName"))
                slots.append({
                    "name": sl.get("Name", ""),
                    "rgb": rgb,
                    "image": img,
                })
            if wname:
                wheels[wname] = slots

    # Parse <Geometries> / <Beam> optical properties
    luminous_flux = None
    beam_angle = None
    field_angle = None
    color_temp = None
    for beam in fixture.findall(".//Geometries//Beam"):
        if luminous_flux is None:
            luminous_flux = _opt_float(beam.get("LuminousFlux"))
        if beam_angle is None:
            beam_angle = _opt_float(beam.get("BeamAngle"))
        if field_angle is None:
            field_angle = _opt_float(beam.get("FieldAngle"))
        if color_temp is None:
            color_temp = _opt_float(beam.get("ColorTemperature"))

    out = {}
    for br, mode in (part for m in fixture.findall(".//DMXMode") for part in _mode_breaks(fixture, m)):
        tracks, names, defs = {}, {}, {}
        physics = {"source": "GDTF " + root.get("DataVersion","") + " / " + mode.get("Name","Mode")}
        speeds = {}
        mode_masters = []
        values = {}
        for channel in mode.findall(".//DMXChannel"):
            lc = channel.find("LogicalChannel")
            if lc is not None:
                name = channel.get("Geometry", "") + "_" + lc.get("Attribute", "")
                values[name] = int(channel.get("Offset").split(",")[0]) - 1
        shutter_ranges = []
        wheel_colors = []
        gobo_slots = []
        prism_on = []
        frost_lo, frost_hi = None, None
        lamp_on, lamp_off, reset_val = None, None, None
        zoom_min_deg, zoom_max_deg = None, None
        axes = {"pan": [], "tilt": []}

        for c in mode.findall(".//DMXChannel"):
            offsets = [int(x) for x in re.findall(r"\d+", c.get("Offset", ""))]
            if not offsets:
                continue
            if max(offsets) > 512 or min(offsets) < 1:
                raise ValueError("The mode exceeds one universe.")
            logicals = c.findall("LogicalChannel")
            logical = logicals[0] if logicals else None
            raw = logical.get("Attribute", "") if logical is not None else c.get("InitialFunction", "")
            ch_attr = attr(raw)
            if raw.lower() == "shutter1":
                ch_attr = "strobe"

            # Collect all ChannelFunctions across LogicalChannels on this DMXChannel
            cfs = []
            for lc in logicals:
                lc_attr = lc.get("Attribute", "") or raw
                for cf in lc.findall("ChannelFunction"):
                    cfs.append((_dmx_to_u8(cf.get("DMXFrom", "0/1")), lc_attr, cf))
            cfs.sort(key=lambda item: item[0])

            # If a channel's logical attribute was Shutter1 but its ChannelFunction is Strobe, treat as strobe
            if ch_attr == "blade1" and any("strobe" in (cf.get("Attribute", "") + " " + cf.get("Name", "")).lower() for _, _, cf in cfs):
                ch_attr = "strobe"

            # Default byte from DMXChannel Default or first ChannelFunction Default
            ch_default = _dmx_to_u8(c.get("Default"), None)
            if ch_default is None and cfs:
                ch_default = _dmx_to_u8(cfs[0][2].get("Default"), None)
            if ch_default is None:
                ch_default = 128 if ch_attr in ("pan", "tilt") else 0

            if ch_attr in axes:
                width = len(offsets)
                functions = sorted(((_dmx_word(cf.get("DMXFrom", "0/1"), width), cf)
                                    for _, _, cf in cfs), key=lambda pair: pair[0])
                default = c.get("Default")
                if default is None and functions:
                    default = functions[0][1].get("Default")
                word = _dmx_word(default, width) if default is not None else 1 << (8*width-1)
                for j, (start, cf) in enumerate(functions):
                    end = functions[j+1][0]-1 if j+1<len(functions) else (1 << (8*width))-1
                    lo, hi = _opt_float(cf.get("PhysicalFrom")), _opt_float(cf.get("PhysicalTo"))
                    if start > end:
                        raise ValueError("Overlapping GDTF axis functions")
                    if lo is not None and hi is not None and lo != hi:
                        axes[ch_attr].append([start, end, lo, hi])
            for i, off in enumerate(offsets):
                if off in tracks:
                    raise ValueError("Overlapping channel in GDTF break " + str(br))
                tracks[off] = ch_attr if i == 0 else (ch_attr + "Fine" if i == 1 and ch_attr in _FINE_CAPABLE else "unused")
                names[off] = raw
                defs[off] = word.to_bytes(width,"big")[i] if ch_attr in axes else (ch_default if i == 0 else 0)

            # Parse ChannelFunction & ChannelSet semantic ranges
            for fi, (cf_from, lc_attr, cf) in enumerate(cfs):
                cf_to = max(cf_from, cfs[fi + 1][0] - 1) if fi + 1 < len(cfs) else 255
                cf_attr_raw = cf.get("Attribute") or lc_attr or raw
                cf_attr = cf_attr_raw.lower()
                cf_name = (cf.get("Name") or "").lower()
                cf_wheel = cf.get("Wheel") or ""
                phys_from = _opt_float(cf.get("PhysicalFrom"))
                phys_to = _opt_float(cf.get("PhysicalTo"))

                master = cf.get("ModeMaster")
                if master:
                    control = values.get(master.split(".")[0])
                    if control is None:
                        raise ValueError("Unsupported or missing ModeMaster " + master)
                    mode_masters.append([offsets[0]-1, cf_from, cf_to, control,
                                         _dmx_to_u8(cf.get("ModeFrom"),0), _dmx_to_u8(cf.get("ModeTo"),255)])
                fade = _opt_float(cf.get("RealFade"))
                ramp = _opt_float(cf.get("RealAcceleration"))
                if ch_attr in ("pan", "tilt") and phys_from is not None and phys_to is not None:
                    if ramp and 0.001 <= ramp <= 120:
                        physics[ch_attr+"_ramp_s"] = ramp
                        if fade and fade >= 2*ramp:
                            speed = abs(phys_to-phys_from)/(fade-ramp)
                            if 10 <= speed <= 2000:
                                speeds[ch_attr+"_speed_dps"] = speed
                    if phys_from > phys_to:
                        physics[ch_attr+"_reversed"] = True
                if ch_attr in ("zoom", "focus", "iris", "frost", "dimmer") and fade and 0.001 <= fade <= 120:
                    physics[ch_attr+"_s"] = fade
                if ch_attr in ("cyan","magenta","yellow","cto","ctb") and fade and 0.001<=fade<=120:
                    physics["filter_s"] = fade
                if ch_attr == "strobe" and "strobe" in cf_attr and phys_from is not None and phys_to is not None and 0 <= min(phys_from, phys_to) and max(phys_from, phys_to) <= 200 and phys_from != phys_to:
                    physics["strobe_hz"] = [phys_from, phys_to]
                if ch_attr == "goboRotation" and cf_attr.endswith("pos"):
                    physics["index_gobo"] = True
                if ch_attr == "prism":
                    for slot in fixture.findall(".//Wheels/Wheel/Slot"):
                        facets = len(slot.findall("Facet"))
                        if 2 <= facets <= 16:
                            physics.update(facets=facets, linear_prism="linear" in slot.get("Name", "").lower())
                            break

                # Physical limits for Pan, Tilt, Zoom
                if (ch_attr == "zoom" or "zoom" in cf_attr) and phys_from is not None and phys_to is not None:
                    zlo, zhi = min(phys_from, phys_to), max(phys_from, phys_to)
                    if zhi > zlo and zhi <= 180.0:
                        zoom_min_deg = round(zlo, 2) if zoom_min_deg is None else min(zoom_min_deg, round(zlo, 2))
                        zoom_max_deg = round(zhi, 2) if zoom_max_deg is None else max(zoom_max_deg, round(zhi, 2))

                csets = []
                for cs in cf.findall("ChannelSet"):
                    csets.append((_dmx_to_u8(cs.get("DMXFrom"), cf_from), cs))
                csets.sort(key=lambda item: item[0])

                # Helper to iterate ranges (ChannelSets if present, else the ChannelFunction itself)
                if csets:
                    ranges = [
                        (
                            max(cf_from, cs_from),
                            max(cs_from, min(cf_to, csets[si + 1][0] - 1)) if si + 1 < len(csets) else cf_to,
                            (cs.get("Name") or "").strip(),
                            int(cs.get("WheelSlotIndex", "0") or 0),
                        )
                        for si, (cs_from, cs) in enumerate(csets)
                    ]
                else:
                    ranges = [(cf_from, cf_to, (cf.get("Name") or "").strip(), 0)]

                # Shutter / Strobe ranges
                if ch_attr == "strobe" or "strobe" in cf_attr or (cf_attr.startswith("shutter") and not cf_attr.startswith("shutterrot")):
                    for r_from, r_to, r_name, _ in ranges:
                        rl = r_name.lower()
                        fallback = f"{cf_name} {cf_attr}".lower()
                        kind_s = None
                        for txt in (rl, fallback):
                            if not txt.strip():
                                continue
                            if any(w in txt for w in ("closed", "close", "blackout")):
                                kind_s = "closed"
                                break
                            if any(w in txt for w in ("strobe", "pulse", "random", "flash", "blink")):
                                kind_s = ("random" if "random" in txt else
                                          ("pulsedown" if "down" in txt or "close" in txt else "pulseup")
                                          if "pulse" in txt else "strobe")
                                break
                            if "open" in txt:
                                kind_s = "open"
                                break
                        if kind_s is not None:
                            shutter_ranges.append({"from": r_from, "to": r_to, "kind": kind_s})

                # Color wheel slots
                if ch_attr == "colorWheel" or (cf_wheel in wheels and "color" in cf_attr):
                    wslots = wheels.get(cf_wheel, [])
                    for r_from, r_to, _r_name, slot_idx in ranges:
                        if 1 <= slot_idx <= len(wslots):
                            rgb = wslots[slot_idx - 1].get("rgb")
                            if rgb is not None:
                                wheel_colors.append([(r_from + r_to) // 2, rgb])

                # Gobo wheel slots (including shake & scroll + embedded PNG data URI)
                if ch_attr in ("gobo", "gobo2") or (cf_wheel in wheels and "gobo" in cf_attr and "rot" not in cf_attr):
                    wslots = wheels.get(cf_wheel, [])
                    cf_shake = "shake" in cf_attr or "shake" in cf_name
                    cf_scroll = any(w in cf_attr or w in cf_name for w in ("spin", "scroll", "wheelspin", "rainbow"))
                    for r_from, r_to, r_name, slot_idx in ranges:
                        rl = r_name.lower()
                        slot_meta = wslots[slot_idx - 1] if 1 <= slot_idx <= len(wslots) else None
                        is_scroll = cf_scroll or any(w in rl for w in ("scroll", "spin", "rainbow"))
                        is_shake = (not is_scroll) and (cf_shake or "shake" in rl)
                        if is_scroll:
                            gid = "scroll"
                        else:
                            gid = _gdtf_gobo_id((slot_meta["name"] if slot_meta and slot_meta.get("name") else r_name))
                        g_entry = {"from": r_from, "to": r_to, "gobo": gid, "shake": is_shake}
                        if not is_scroll and slot_meta and slot_meta.get("image"):
                            g_entry["image"] = slot_meta["image"]
                        gobo_slots.append(g_entry)

                # Prism ON ranges
                if ch_attr == "prism" or ("prism" in cf_attr and "rot" not in cf_attr):
                    for r_from, r_to, r_name, _ in ranges:
                        rl = f"{r_name} {cf_name}".lower()
                        if any(w in rl for w in ("open", "off", "none", "no prism", "stop")):
                            continue
                        if r_to >= r_from and (r_from > 0 or "prism" in rl):
                            prism_on.append([r_from, r_to])

                # Frost range
                if ch_attr == "frost" or "frost" in cf_attr:
                    for r_from, r_to, r_name, _ in ranges:
                        rl = r_name.lower()
                        if rl in ("open", "off", "none", "no frost") and r_from == 0 and r_to < 255:
                            continue
                        frost_lo = r_from if frost_lo is None else min(frost_lo, r_from)
                        frost_hi = r_to if frost_hi is None else max(frost_hi, r_to)

                # Lamp ON / Lamp OFF / Reset detection
                for r_from, r_to, r_name, _ in ranges:
                    rl = f"{r_name} {cf_name} {cf_attr}".lower()
                    mid = (r_from + r_to) // 2
                    if lamp_on is None and ("lamp on" in rl or "lampon" in rl or "lamp_on" in rl):
                        lamp_on = mid
                    if lamp_off is None and ("lamp off" in rl or "lampoff" in rl or "lamp_off" in rl):
                        lamp_off = mid
                    if reset_val is None and "reset" in rl and not any(w in rl for w in ("no reset", "noreset", "idle", "none")):
                        reset_val = mid

        if tracks:
            label = mode.get("Name", "Mode")
            n = max(tracks)
            channels_list = [tracks.get(i, "unused") for i in range(1, n + 1)]
            labels_list = [names.get(i, "") for i in range(1, n + 1)]
            defaults_list = [defs.get(i, 0) for i in range(1, n + 1)]
            if reset_val is not None:
                for idx_c, ch_a in enumerate(channels_list):
                    if ch_a in ("lamp", "reset"):
                        defaults_list[idx_c] = _safe_lamp_default(defaults_list[idx_c], reset_val)
            p = profile(fixture.get("Name", "Fixture") + " · " + label, channels_list, labels=labels_list)
            for axis, ranges in axes.items():
                if not ranges:
                    continue
                limits = [deg for r in ranges for deg in r[2:]]
                travel = max(limits)-min(limits)
                if not 1 <= travel <= (1080 if axis=="pan" else 720):
                    raise ValueError("Unsupported " + axis + " travel")
                p[axis] = travel
                physics[axis+"_functions"] = ranges
            if any(d != 0 for d in defaults_list):
                p["defaults"] = defaults_list
            if wheel_colors:
                p["wheel"] = wheel_colors
            if shutter_ranges:
                p["shutter"] = shutter_ranges
            if gobo_slots:
                p["gobos"] = gobo_slots
            if prism_on:
                p["prism_on"] = prism_on
            if frost_lo is not None and frost_hi is not None and frost_lo <= frost_hi:
                p["frost_range"] = [frost_lo, frost_hi]
            if lamp_on is not None:
                p["lamp_on"] = lamp_on
            if lamp_off is not None:
                p["lamp_off"] = lamp_off
            if reset_val is not None:
                p["reset_val"] = reset_val
            if zoom_min_deg is not None:
                p["zoom_min_deg"] = zoom_min_deg
            if zoom_max_deg is not None:
                p["zoom_max_deg"] = zoom_max_deg
            if luminous_flux is not None:
                p["luminous_flux"] = luminous_flux
            if beam_angle is not None:
                p["beam_angle"] = beam_angle
            if field_angle is not None:
                p["field_angle"] = field_angle
            if color_temp is not None:
                p["color_temp"] = color_temp
            p.update(speeds)
            p["physics"] = physics
            p["mode_masters"] = mode_masters
            p["dmx_break"] = br
            if "unused" in channels_list:
                p["warning"]="Unmapped or sparse DMX channels in "+label
            if missing_media:
                p["warning"] = p.get("warning","") + " Unavailable wheel media, using generic masks: " + ", ".join(missing_media[:5])
            p["gdtf_mode"] = label
            key = label if br == 1 else f"{label} · Break {br}"
            if br != 1:
                p["name"] += f" · Break {br}"
            if key in out:
                raise ValueError("Ambiguous GDTF mode " + key)
            out[key] = p
    return out

def point(x=0,y=0,z=0):
    return dict(x=float(x), y=float(y), z=float(z))

_FXT_GOBOS = {
    "estrella": "star", "corazon": "heart", "triangulo": "triangle", "cuadro": "squares",
    "flor": "flower", "circulo": "ring", "puntos": "dots", "espiral": "spiral",
    "rayas": "lines", "cruz": "cross", "hojas": "breakup", "sol": "sun",
    "media-luna": "ring", "rombo": "squares", "burbujas": "dots", "rejilla": "lines",
    "copo": "star", "nota": "dots", "relampago": "breakup", "llama": "breakup",
}

def _strip_accents(text):
    norm = unicodedata.normalize("NFKD", str(text or ""))
    return "".join(c for c in norm if not unicodedata.combining(c))

def _fxt_channel_attr(name):
    low = _strip_accents(name).strip().lower()
    # Strip trailing cell/ring indices like "Rojo 1", "Verde 2" or "Aro " prefix
    for prefix in ("aro ", "ring "):
        if low.startswith(prefix):
            low = low[len(prefix):].strip()
    base = re.sub(r"\s+\d+$", "", low).strip()
    for keys, dest in (
        (("pan fino", "pan fine", "x fine"), "panFine"),
        (("tilt fino", "tilt fine", "y fine"), "tiltFine"),
        (("velocidad xy", "velocidad", "pt speed", "pan/tilt speed", "speed"), "speed"),
        (("rojo", "red"), "red"),
        (("verde", "green"), "green"),
        (("azul", "blue"), "blue"),
        (("blanco", "white", "ww", "cw", "warm white", "cold white", "cool white"), "white"),
        (("ambar", "amber"), "amber"),
        (("uv", "ultravioleta", "ultraviolet"), "uv"),
        (("cian", "cyan"), "cyan"),
        (("amarillo", "yellow"), "yellow"),
        (("magenta",), "magenta"),
        (("lampara", "lamp"), "lamp"),
        (("reset",), "reset"),
        (("niebla", "humo", "smoke", "fog", "haze"), "fog"),
        (("dimmer", "intensity", "master"), "dimmer"),
        (("obturador", "shutter", "strobe", "estrobo"), "strobe"),
        (("pan",), "pan"),
        (("tilt",), "tilt"),
        (("foco", "focus"), "focus"),
        (("zoom",), "zoom"),
        (("iris",), "iris"),
        (("frost",), "frost"),
        (("rotacion de prisma", "prism rotation", "prism rot"), "prismRotation"),
        (("prisma 2", "prism 2"), "prism2"),
        (("prisma", "prism"), "prism"),
    ):
        if base in keys or low in keys:
            return dest
    return attr(low)

def _unpack_pff(data):
    pos, total = 0, len(data)
    while pos < total:
        nul1 = data.find(b"\x00", pos)
        if nul1 < 0:
            raise ValueError("Invalid PFF archive: missing entry name terminator.")
        name = data[pos:nul1].decode("latin-1", "replace")
        nul2 = data.find(b"\x00", nul1 + 1)
        if nul2 < 0:
            raise ValueError("Invalid PFF archive: missing entry size terminator.")
        try:
            size = int(data[nul1 + 1:nul2].decode("ascii"))
        except ValueError as err:
            raise ValueError("Invalid PFF archive: invalid entry size.") from err
        if size < 0 or size > 32_000_000 or nul2 + 1 + size > total:
            raise ValueError("Invalid PFF archive: entry size out of bounds.")
        raw = data[nul2 + 1:nul2 + 1 + size]
        if name.lower().endswith(".fxt"):
            return raw.decode("cp1252", errors="replace")
        pos = nul2 + 1 + size
    raise ValueError("The PFF archive does not contain an FXT profile.")

def _map_color_wheel(entries):
    colors = []
    for i, (val, text) in enumerate(entries):
        nxt = entries[i + 1][0] - 1 if i + 1 < len(entries) else 255
        hi = max(val, min(255, nxt))
        m = re.match(r"^(#[0-9a-fA-F]{6})", text.strip())
        if m and 0 <= val <= 255:
            colors.append({"from": val, "to": hi, "color": m.group(1).lower()})
    return colors

def _map_gobo_name(tag):
    return _FXT_GOBOS.get(tag, "dots")

def _map_gobo_wheel(entries):
    gobos = []
    seen_gobos = []
    for i, (val, text) in enumerate(entries):
        nxt = entries[i + 1][0] - 1 if i + 1 < len(entries) else 255
        hi = max(val, min(255, nxt))
        if not (0 <= val <= 255):
            continue
        t = text.strip().lower()
        if t == "#ffffff":
            gobos.append({"from": val, "to": hi, "gobo": "open", "shake": False})
        elif t.startswith("#auto-"):
            gobos.append({"from": val, "to": hi, "gobo": "scroll", "shake": False})
        elif t.startswith("#shake-"):
            m = re.match(r"^#shake-([0-9]+)(?:-([a-z0-9-]+))?$", t)
            idx = int(m.group(1)) - 1 if m else -1
            if m and m.group(2):
                g_name = _map_gobo_name(m.group(2))
            elif 0 <= idx < len(seen_gobos):
                g_name = seen_gobos[idx]
            else:
                g_name = "dots"
            gobos.append({"from": val, "to": hi, "gobo": g_name, "shake": True})
        elif t.startswith("#gobo-"):
            g_name = _map_gobo_name(t[6:])
            seen_gobos.append(g_name)
            gobos.append({"from": val, "to": hi, "gobo": g_name, "shake": False})
        else:
            seen_gobos.append("dots")
            gobos.append({"from": val, "to": hi, "gobo": "dots", "shake": False})
    return gobos

def _safe_lamp_default(candidate, reset_val):
    val = max(0, min(255, int(candidate)))
    if reset_val > 0 and abs(val - reset_val) <= 5:
        for alt in (0, 128, 64, 200):
            if abs(alt - reset_val) > 5:
                return alt
    return val

def fxt_profile(path, ext):
    data = path.read_bytes()
    if len(data) > 32_000_000:
        raise ValueError("The fixture file exceeds the import limit.")
    text = _unpack_pff(data) if ext == ".pff" else data.decode("cp1252", errors="replace")
    lines = text.splitlines()
    idx = 0

    def next_str(default=""):
        nonlocal idx
        if idx >= len(lines):
            return default
        val = lines[idx]
        idx += 1
        return val

    def next_int(default=0):
        s = next_str("").strip()
        if not s:
            return default
        try:
            return int(s)
        except ValueError:
            return default

    def read_wheel():
        ch = next_int(0)
        entries = []
        if ch > 0:
            count = max(0, next_int(0))
            for _ in range(count):
                v = next_int(0)
                label = next_str("")
                entries.append((v, label))
        return ch, entries

    fabricante = next_str().strip() or "Personalizado"
    _comments_hdr = next_str()
    comentario = next_str().strip().strip('"')
    nombre = next_str().strip() or path.stem
    n_canales = next_int(0)
    if not 1 <= n_canales <= 512:
        raise ValueError("A profile must use between 1 and 512 channels.")
    pan_ch = next_int(0)
    tilt_ch = next_int(0)
    _imagen = next_str()

    gobo1_ch, gobo1_entries = read_wheel()
    color1_ch, color1_entries = read_wheel()
    gobo2_ch, gobo2_entries = read_wheel()
    color2_ch, color2_entries = read_wheel()

    obturador_ch = next_int(0)
    abierto = next_int(0)
    cerrado = next_int(0)

    rgb_flag = next_int(0)
    if rgb_flag == 1:
        rojo_ch, verde_ch, azul_ch = next_int(0), next_int(0), next_int(0)
    else:
        rojo_ch = verde_ch = azul_ch = 0

    nombres = [next_str(f"Channel {i + 1}").strip() for i in range(n_canales)]

    strobe_ch = next_int(0)
    strobe_slow = next_int(0)
    strobe_mid = next_int(0)
    strobe_fast = next_int(0)
    dimmer_ch = next_int(0)
    iris_ch = next_int(0)
    foco_ch = next_int(0)
    zoom_ch = next_int(0)
    reset_ch = next_int(0)
    reset_val = next_int(0)
    gobo_rot1_ch = next_int(0)
    gobo_rot2_ch = next_int(0)
    prisma_ch = next_int(0)

    omision = None
    frost_from = None
    frost_to = None
    prism_on = 0
    dimmer_0 = None
    dimmer_100 = None
    tipo_tag = None
    rainbow_values = []
    ring_slots = []
    auto_programs = []
    speed_links = []
    macro_entries = []

    macros_hdr = next_str()
    if macros_hdr.strip().lower() == "macros":
        macro_total = max(0, next_int(0) - 2)
        for _ in range(macro_total):
            vec = [next_int(-1) for _ in range(n_canales)]
            marca = next_str("").strip()
            low_m = marca.lower()
            if low_m == "#omision":
                omision = vec
            elif low_m == "#frost-desde":
                frost_from = next((v for v in vec if v >= 0), None)
            elif low_m == "#frost-hasta":
                frost_to = next((v for v in vec if v >= 0), None)
            elif low_m == "#prisma":
                prism_on = next((v for v in vec if v >= 0), 0)
            elif low_m == "#dimmer-0":
                dimmer_0 = next((v for v in vec if v >= 0), None)
            elif low_m == "#dimmer-100":
                dimmer_100 = next((v for v in vec if v >= 0), None)
            elif low_m.startswith("#tipo:"):
                tipo_tag = low_m[6:].strip()
            elif low_m in ("#arcoiris-lento", "#arcoiris-medio", "#arcoiris-rapido"):
                speed_label = low_m[10:]
                for ch_idx, v in enumerate(vec):
                    if v >= 0:
                        rainbow_values.append([speed_label, ch_idx + 1, max(0, min(255, v))])
            elif low_m.startswith("#aro:"):
                val = next((v for v in vec if v >= 0), None)
                tag = marca[5:].strip().lower()
                if val is not None and tag:
                    ring_slots.append([max(0, min(255, val)), tag])
            elif low_m.startswith("#modo-auto:"):
                val = next((v for v in vec if v >= 0), None)
                try:
                    prog_num = int(low_m[11:].strip())
                except ValueError:
                    prog_num = None
                if val is not None and prog_num is not None and prog_num >= 1:
                    auto_programs.append([max(0, min(255, val)), prog_num])
            elif low_m.startswith("#velocidad-de:"):
                speed_ch = next((ch_idx + 1 for ch_idx, v in enumerate(vec) if v >= 0), None)
                try:
                    effect_ch = int(low_m[14:].strip())
                except ValueError:
                    effect_ch = None
                if speed_ch is not None and effect_ch is not None and 1 <= effect_ch <= n_canales:
                    speed_links.append([speed_ch, effect_ch])
            elif low_m.startswith("#macro:"):
                val = next((v for v in vec if v >= 0), None)
                macro_name = marca[7:].strip()
                if val is not None and macro_name:
                    macro_entries.append([max(0, min(255, val)), macro_name])

    ambar_ch = next_int(0)
    _unused1 = next_int(0)
    frost_ch = next_int(0)
    gobo3_ch, gobo3_entries = read_wheel()
    pan_fino_ch = next_int(0)
    tilt_fino_ch = next_int(0)
    _unused2 = next_int(0)
    prisma_rot_ch = next_int(0)
    _unused3 = next_int(0)
    lampara_ch = next_int(0)
    lampara_encender = next_int(0)
    lampara_apagar = next_int(0)
    _unused4 = next_int(0)
    _unused5 = next_int(0)
    niebla_ch = next_int(0)
    ventilador_ch = next_int(0)

    fn_map = {}
    for ch_num, attr_name in (
        (pan_ch, "pan"), (pan_fino_ch, "panFine"),
        (tilt_ch, "tilt"), (tilt_fino_ch, "tiltFine"),
        (dimmer_ch, "dimmer"),
        (obturador_ch, "strobe"), (strobe_ch, "strobe"),
        (rojo_ch, "red"), (verde_ch, "green"), (azul_ch, "blue"),
        (ambar_ch, "amber"),
        (color1_ch, "colorWheel"), (color2_ch, "colorWheel"),
        (gobo1_ch, "gobo"), (gobo2_ch, "gobo2"), (gobo3_ch, "gobo3"),
        (gobo_rot1_ch, "goboRotation"), (gobo_rot2_ch, "goboRotation"),
        (iris_ch, "iris"), (foco_ch, "focus"), (zoom_ch, "zoom"), (frost_ch, "frost"),
        (prisma_ch, "prism"), (prisma_rot_ch, "prismRotation"),
        (reset_ch, "reset"), (lampara_ch, "lamp"),
        (niebla_ch, "fog"), (ventilador_ch, "fan"),
    ):
        if ch_num > 0:
            fn_map[ch_num] = attr_name

    shutter_ranges = []
    if obturador_ch > 0 or strobe_ch > 0:
        if obturador_ch > 0 and abierto != cerrado:
            shutter_ranges.append({"from": cerrado, "to": cerrado, "kind": "closed"})
            shutter_ranges.append({"from": abierto, "to": abierto, "kind": "open"})
        elif obturador_ch > 0 and abierto > 0:
            shutter_ranges.append({"from": abierto, "to": abierto, "kind": "open"})
        strobe_pts = [v for v in (strobe_slow, strobe_mid, strobe_fast) if v > 0]
        if strobe_ch > 0 and strobe_pts:
            shutter_ranges.append({"from": min(strobe_pts), "to": max(strobe_pts), "kind": "strobe"})
        shutter_ranges.sort(key=lambda r: r["from"])

    channels = []
    for i in range(n_canales):
        ch_num = i + 1
        label = nombres[i] or f"Channel {ch_num}"
        ch_attr = fn_map.get(ch_num) or _fxt_channel_attr(label)

        om_val = omision[i] if omision and i < len(omision) and omision[i] >= 0 else None
        if ch_attr in ("lamp", "reset"):
            if om_val is not None:
                default_val = _safe_lamp_default(om_val, reset_val)
            elif ch_attr == "lamp" and lampara_encender > 0:
                default_val = _safe_lamp_default(lampara_encender, reset_val)
            else:
                default_val = _safe_lamp_default(0, reset_val)
        elif om_val is not None:
            default_val = max(0, min(255, om_val))
        elif ch_attr == "dimmer":
            default_val = dimmer_100 if dimmer_100 is not None else 255
        elif ch_attr == "strobe":
            default_val = abierto if obturador_ch > 0 else 0
        elif ch_attr in ("pan", "tilt"):
            default_val = 128
        elif ch_attr in ("red", "green", "blue"):
            default_val = 255
        else:
            default_val = 0

        entry = {"attr": ch_attr, "label": label, "default": default_val}
        if ch_attr == "strobe" and shutter_ranges and ch_num in (obturador_ch, strobe_ch):
            entry["ranges"] = shutter_ranges
        if ch_num == color1_ch and color1_entries:
            colors = _map_color_wheel(color1_entries)
            if colors:
                entry["colors"] = colors
        elif ch_num == color2_ch and color2_entries:
            colors = _map_color_wheel(color2_entries)
            if colors:
                entry["colors"] = colors
        if ch_num == gobo1_ch and gobo1_entries:
            gobos = _map_gobo_wheel(gobo1_entries)
            if gobos:
                entry["gobos"] = gobos
        elif ch_num == gobo2_ch and gobo2_entries:
            gobos = _map_gobo_wheel(gobo2_entries)
            if gobos:
                entry["gobos"] = gobos
        elif ch_num == gobo3_ch and gobo3_entries:
            gobos = _map_gobo_wheel(gobo3_entries)
            if gobos:
                entry["gobos"] = gobos
        if ch_num == prisma_ch and prism_on > 0:
            entry["ranges"] = [{"from": prism_on, "to": 255, "kind": "on"}]
        channels.append(entry)

    hay = f"{nombre} {comentario}".lower()
    known_class = False
    if tipo_tag == "laser" or (tipo_tag is None and "laser" in hay):
        visual, known_class = "laser", True
    elif tipo_tag == "cabeza" or (tipo_tag is None and (pan_ch > 0 or tilt_ch > 0)):
        visual, known_class = ("beam" if "beam" in hay else "moving"), True
    elif niebla_ch > 0 or any(w in hay for w in ("fog", "smoke", "haze", "niebla", "humo")):
        visual, known_class = "fog", True
    elif tipo_tag == "par" or (tipo_tag is None and (dimmer_ch > 0 or rojo_ch > 0)):
        visual, known_class = "par", True
    else:
        visual = "par"

    out = {
        "name": f"{fabricante} · {nombre} ({n_canales}ch)",
        "visual": visual,
        "panRange": 540,
        "tiltRange": 270,
        "channels": channels,
    }
    if frost_from is not None and frost_to is not None and frost_from <= frost_to:
        out["frostRange"] = [frost_from, frost_to]
    if lampara_ch > 0 and lampara_encender > 0:
        out["lampOn"] = lampara_encender
    if lampara_ch > 0 and lampara_apagar > 0:
        out["lampOff"] = lampara_apagar
    if reset_ch > 0 and reset_val > 0:
        out["resetVal"] = reset_val
    if rainbow_values:
        out["rainbowValues"] = rainbow_values
    if ring_slots:
        out["ringSlots"] = ring_slots
    if auto_programs:
        out["autoPrograms"] = auto_programs
    if speed_links:
        out["speedLinks"] = speed_links
    if macro_entries:
        out["macros"] = macro_entries
    if not known_class and any(c["attr"] == "unused" for c in channels):
        out["unverified"] = True
    return out

def _parse_mvr_address(fixture_node, dmx_break):
    addr_nodes = fixture_node.findall("Addresses/Address")
    chosen = next((a for a in addr_nodes if int(a.get("break","0")) == dmx_break-1), None)
    if chosen is None:
        raise ValueError(f"Missing MVR address for break {dmx_break}")
    raw = (chosen.text or "").strip()
    if "." in raw:
        universe, address = map(int, raw.split(".", 1))
    else:
        universe, address = divmod(int(raw)-1, 512)
        universe += 1
        address += 1
    if not (1 <= universe <= 63999 and 1 <= address <= 512):
        raise ValueError("Invalid MVR address " + raw)
    return universe, address

_IDENTITY = [1,0,0, 0,1,0, 0,0,1, 0,0,0]
def _mvr_compose(parent, text):
    if not text or not text.strip():
        return parent
    local = list(map(float,re.findall(r"[-+]?(?:\d*\.)?\d+(?:[eE][-+]?\d+)?", text)))
    if len(local) != 12 or not all(math.isfinite(x) for x in local):
        raise ValueError("Malformed MVR transform")
    return [sum(parent[3*k+i]*local[3*j+k] for k in range(3)) +
            (parent[9+i] if j==3 else 0) for j in range(4) for i in range(3)]

def _mvr_nodes(node, parent=_IDENTITY, depth=0):
    if depth>64:
        raise ValueError("MVR object hierarchy is too deep")
    world = _mvr_compose(parent, node.findtext("Matrix"))
    if node.tag in ("Fixture","SceneObject","Truss","Support","VideoScreen"):
        yield node,world
    for child in node:
        if child.tag not in ("Matrix","Addresses","Geometries","CustomCommands"):
            yield from _mvr_nodes(child,world,depth+1)

def _mvr_pose(a):
    origin = point(a[9]/1000.0, a[11]/1000.0, -a[10]/1000.0)
    cols = []
    for col in (a[0:3],a[3:6],a[6:9]):
        length = math.hypot(*col)
        if length < 1e-8:
            raise ValueError("Degenerate MVR transform")
        cols.extend(x/length for x in col)
    a = cols
    z = math.asin(max(-1.0, min(1.0, a[2])))
    if abs(math.cos(z)) < 1e-7:
        x, y = 0., math.atan2(-a[3],a[4])
    else:
        x, y = math.atan2(a[5],a[8]), math.atan2(a[1],a[0])
    return origin,point(*map(math.degrees,(x,y,z)))

def _triangles_3ds(data, world, budget):
    # Only static 3DS triangle lists, in the MVR millimetre basis.
    def chunks(i, end, depth=0):
        if depth>12:
            raise ValueError("3DS nesting limit")
        while i<end:
            if end-i<6:
                raise ValueError("Truncated 3DS chunk")
            kind, size=struct.unpack_from("<HI",data,i)
            if size<6 or size>end-i:
                raise ValueError("Invalid 3DS chunk length")
            a,b=i+6,i+size
            if kind==0x4000:
                a=data.index(b"\x00",a,b)+1
            if kind in (0x4d4d,0x3d3d,0x4000):
                yield from chunks(a,b,depth+1)
            else:
                yield kind,a,b
            i=b

    def records(a,b,fmt):
        if b-a<2:
            raise ValueError("Missing 3DS count")
        n=struct.unpack_from("<H",data,a)[0]
        stop=a+2+struct.calcsize(fmt)*n
        if stop>b:
            raise ValueError("Invalid 3DS array")
        return struct.iter_unpack(fmt,data[a+2:stop])

    triangles=[]
    for kind,a,b in chunks(0,len(data)):
        if kind!=0x4100:
            continue
        vertices=[]
        faces=[]
        for key,x,y in chunks(a,b):
            if key==0x4110:
                for xyz in records(x,y,"<fff"):
                    t=[world[9+j]+sum(world[3*k+j]*xyz[k] for k in range(3)) for j in range(3)]
                    if not all(math.isfinite(c) and abs(c)<1e9 for c in t):
                        raise ValueError("Invalid 3DS coordinate")
                    vertices.append(point(t[0]/1000,t[2]/1000,-t[1]/1000))
            if key==0x4120:
                faces=list(records(x,y,"<HHHH"))
        for i,j,k,_ in faces:
            if len(triangles)>=budget or max(i,j,k)>=len(vertices):
                raise ValueError("Invalid or excessive 3DS faces")
            triangles.append([vertices[i],vertices[j],vertices[k]])
    if not triangles:
        raise ValueError("No static 3DS triangle mesh")
    return triangles

def mvr(data):
    """Parse MVR 1.6 archive: GeneralSceneDescription.xml + embedded .gdtf files."""
    profiles, fixtures = [], []
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        zip_map = {k.lower(): k for k in z.namelist()}
        scene_key = next((k for k in z.namelist() if k.lower().endswith("generalscenedescription.xml")), None)
        if not scene_key:
            raise ValueError("The MVR GeneralSceneDescription.xml is missing.")
        root = xml(entry(z, scene_key))
        modes = {}
        uuids = []
        seen = set()
        meshes, warnings = [], set()
        remaining = 100000
        asset_bytes = 0
        for f,world in _mvr_nodes(root):
            if f.tag!="Fixture":
                for geo in f.findall("Geometries/*"):
                    name=geo.get("fileName","")
                    key=zip_map.get(name.lower())
                    if not key or not key.lower().endswith(".3ds") or geo.tag!="Geometry3D":
                        warnings.add("Missing or unsupported MVR geometry: "+(name or geo.tag))
                        continue
                    asset_bytes+=z.getinfo(key).file_size
                    if asset_bytes>96000000 or len(meshes)>=300:
                        raise ValueError("MVR scene exceeds the geometry limit")
                    tri=_triangles_3ds(entry(z,key),_mvr_compose(world,geo.findtext("Matrix")),remaining)
                    remaining-=len(tri)
                    meshes.append([f.get("name") or name,tri])
                continue
            uuid = f.get("uuid","")
            if uuid and uuid in seen:
                raise ValueError("Duplicate MVR fixture UUID " + uuid)
            seen.add(uuid)
            spec = (f.findtext("GDTFSpec", "") or "").strip()
            mode_name = (f.findtext("GDTFMode", "") or "").strip()
            gdtf_key = (
                zip_map.get(spec.lower())
                or zip_map.get((spec + ".gdtf").lower())
                or next((k for k in z.namelist() if k.lower().endswith("/" + spec.lower())), None)
            )
            parts = []
            if gdtf_key:
                if gdtf_key not in modes:
                    modes[gdtf_key] = gdtf(entry(z, gdtf_key))
                mode_dict = modes[gdtf_key]
                parts = [p for p in mode_dict.values() if p["gdtf_mode"].casefold()==mode_name.casefold()]
            if not parts:
                why = "Missing GDTF" if not gdtf_key else "Missing or ambiguous mode"
                label = f"{why}: {spec} / {mode_name}"
                # Reserve only the known start address. Never infer a DMX footprint.
                parts = [dict(name=label,kind="Dimmer",channels=["unused"],unverified=True,
                              pan=540,tilt=270,dmx_break=int(a.get("break","0"))+1,warning=label)
                         for a in f.findall("Addresses/Address")]
                if not parts:
                    raise ValueError("No address for " + label)
            origin, rot = _mvr_pose(world)
            fid = (f.findtext("FixtureID", "") or "").strip()
            fname = f.get("name","").strip() or "Fixture"
            if fid and fid not in fname:
                fname += " #" + fid
            addresses = [int(a.get("break", "0"))+1 for a in f.findall("Addresses/Address")]
            if len(set(addresses)) != len(addresses) or set(addresses) != {p["dmx_break"] for p in parts}:
                raise ValueError("Duplicate or unmatched MVR break in " + fname)
            for p in parts:
                br = p["dmx_break"]
                universe, address = _parse_mvr_address(f,br)
                if p not in profiles:
                    profiles.append(p)
                suffix = f" · Break {br}" if len(parts)>1 else ""
                fixtures.append((fname+suffix,profiles.index(p),universe,address,origin,rot))
                uuids.append(uuid)
    return dict(profiles=profiles, fixtures=fixtures,uuids=uuids,meshes=meshes,warnings=sorted(warnings))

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
        res = mvr(path.read_bytes())
        return res
    elif ext in (".fxt", ".pff"):
        raw_profiles.append(fxt_profile(path, ext))
    else:
        raise ValueError("Choose a GDTF, QXF, OFL JSON, MVR, .fxt, .pff or exported CSV file.")
    return dict(profiles=profiles,fixtures=fixtures,raw_profiles=raw_profiles)

if __name__ == "__main__":
    try:
        print(json.dumps(read(Path(sys.argv[1])),allow_nan=False))
    except (OSError,ValueError,KeyError,TypeError,ET.ParseError,zipfile.BadZipFile) as error:
        sys.exit(str(error))

