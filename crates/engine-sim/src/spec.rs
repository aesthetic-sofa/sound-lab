//! An engine as a file: its numbers, each with a unit, the range it may
//! lie in and what it is. One table (`spec!` below) makes the struct the
//! simulation reads, the file's keys, the sliders of the window and what
//! a calibration may move.
//!
//! The file is lines of `key = value` under `[section]`s, `#` begins a
//! remark. What a file leaves out is taken from the rules in
//! `Spec::sized`, which make a plausible engine of the cylinders'
//! number, bore, stroke and top speed.

/// One number of an engine.
pub struct Field {
    pub section: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub low: f64,
    pub high: f64,
    pub help: &'static str,
    pub get: fn(&Spec) -> f64,
    pub set: fn(&mut Spec, f64),
}

/// The cylinders, a number for each in every list.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The crank angle each fires at (degrees, 0 to 720).
    pub fires: Vec<f64>,
    /// Which exhaust collector each feeds (from 1).
    pub bank: Vec<usize>,
    /// How much longer each one's primary pipe is than the others' (mm).
    pub longer: Vec<f64>,
    /// How much more each burns than the others (%).
    pub richer: Vec<f64>,
    /// How loud each is heard through the structure at the airbox (1: as the others).
    pub nearer: Vec<f64>,
}

macro_rules! spec {
    ($( $section:ident : $Section:ident, $title:literal { $( $name:ident = $default:literal, $unit:literal, $low:literal to $high:literal, $help:literal; )* } )*) => {
        $(
            #[doc = $title]
            #[derive(Clone, Debug, PartialEq)]
            pub struct $Section { $( #[doc = $help] pub $name: f64, )* }
            impl Default for $Section {
                fn default() -> Self { Self { $( $name: $default, )* } }
            }
        )*

        /// An engine.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Spec {
            pub name: String,
            pub layout: Layout,
            $( pub $section: $Section, )*
        }

        /// Every single number of an engine, in the file's order.
        pub const FIELDS: &[Field] = &[ $( $( Field {
            section: stringify!($section), name: stringify!($name), unit: $unit, low: $low, high: $high, help: $help,
            get: |s| s.$section.$name, set: |s, v| s.$section.$name = v,
        }, )* )* ];

        /// The sections' names and titles, in order.
        pub const SECTIONS: &[(&str, &str)] = &[ $( (stringify!($section), $title), )* ];

        impl Spec {
            fn plain(name: &str, layout: Layout) -> Self {
                Self { name: name.to_string(), layout, $( $section: $Section::default(), )* }
            }
        }
    };
}

spec! {
    block: Block, "The cylinders" {
        bore = 80.0, "mm", 50.0 to 130.0, "cylinder bore";
        stroke = 53.0, "mm", 30.0 to 120.0, "piston stroke";
        rod = 105.0, "mm", 70.0 to 220.0, "connecting rod, centre to centre";
        compression = 16.0, "", 7.0 to 18.0, "geometric compression ratio";
        wall = 480.0, "K", 380.0 to 650.0, "mean temperature of the cylinder's walls";
        heat = 0.8, "", 0.2 to 2.0, "heat lost to the walls against the usual rule's (Woschni)";
        friction = 1.0, "", 0.3 to 2.5, "friction against the usual rule's (Yagi)";
    }
    intake: Intake, "Intake valves and ports" {
        valves = 2.0, "", 1.0 to 3.0, "valves a cylinder";
        diameter = 34.0, "mm", 18.0 to 60.0, "valve head diameter";
        lift = 11.0, "mm", 5.0 to 20.0, "greatest lift";
        opens = 5.0, "deg", -40.0 to 80.0, "a millimetre open this long before the top dead centre between the strokes";
        closes = 35.0, "deg", -110.0 to 110.0, "down to a millimetre this long after bottom dead centre (under nought: before it, for more boost and less compression)";
        fullness = 1.0, "", 0.5 to 2.0, "how full the lift curve is (1: a racing cam's)";
        flow = 0.62, "", 0.3 to 0.8, "most effective area against the valves' heads: how well the port flows";
        length = 270.0, "mm", 60.0 to 600.0, "valve to the trumpet's mouth, port and all";
        pipe = 44.0, "mm", 20.0 to 75.0, "bore of the port and runner";
        mouth = 51.0, "mm", 20.0 to 120.0, "bore of the trumpet at its mouth";
    }
    exhaust: Exhaust, "Exhaust valves and ports" {
        valves = 2.0, "", 1.0 to 3.0, "valves a cylinder";
        diameter = 28.5, "mm", 15.0 to 50.0, "valve head diameter";
        lift = 10.0, "mm", 5.0 to 20.0, "greatest lift";
        opens = 50.0, "deg", 10.0 to 110.0, "a millimetre open this long before bottom dead centre: sooner is louder and sharper";
        closes = 5.0, "deg", -40.0 to 80.0, "down to a millimetre this long after top dead centre";
        fullness = 1.0, "", 0.5 to 2.0, "how full the lift curve is (1: a racing cam's)";
        flow = 0.60, "", 0.3 to 0.8, "most effective area against the valves' heads: how well the port flows";
        primary = 340.0, "mm", 80.0 to 1500.0, "valve to collector, port and all";
        pipe = 40.0, "mm", 20.0 to 70.0, "bore of the primary pipe";
        collector = 50.0, "mm", 25.0 to 110.0, "bore after a collector";
        secondary = 200.0, "mm", 40.0 to 2000.0, "collector to the turbine, or to where the banks meet";
        merge = 14.0, "deg", 0.0 to 60.0, "angle of each primary to the collector's axis";
        wall = 950.0, "K", 400.0 to 1250.0, "temperature of the exhaust pipes' walls";
    }
    tailpipe: Tailpipe, "Tailpipe" {
        pipes = 1.0, "", 1.0 to 4.0, "1: the banks join one pipe; as many as the collectors: each its own";
        length = 900.0, "mm", 50.0 to 4000.0, "turbine, or where the banks meet, to the open end";
        bore = 110.0, "mm", 30.0 to 160.0, "bore where it begins";
        mouth = 110.0, "mm", 30.0 to 180.0, "bore at the open end";
        wall = 750.0, "K", 300.0 to 1200.0, "temperature of its wall";
        silencer = 0.0, "l", 0.0 to 30.0, "volume of a silencer's chamber half way along (0: none)";
    }
    turbo: Turbo, "Turbocharger" {
        boost = 0.0, "bar", 0.0 to 5.0, "pressure in the plenum over the air's at full load (0: no turbocharger)";
        below = 7500.0, "rpm", 1000.0 to 15000.0, "under this speed the boost falls in proportion";
        nozzle = 11.5, "cm2", 2.0 to 40.0, "the turbine's effective area, all entries together";
        entries = 2.0, "", 1.0 to 2.0, "1: the banks meet before the turbine; 2: each has its own entry";
        turbine = 95.0, "mm", 30.0 to 160.0, "turbine wheel's diameter";
        compressor = 105.0, "mm", 30.0 to 160.0, "compressor wheel's diameter";
        head = 0.56, "", 0.3 to 0.7, "what the compressor makes of its rim's speed: the lower, the faster it turns for a boost";
        blades = 7.0, "", 4.0 to 14.0, "compressor's full blades";
        vanes = 11.0, "", 7.0 to 16.0, "turbine's blades";
        efficiency = 0.74, "", 0.4 to 0.85, "of turbine and of compressor at their best";
        inertia = 8.0e-5, "kg m2", 1.0e-6 to 1.0e-3, "of the wheels and shaft";
        gate = 30.0, "mm", 5.0 to 60.0, "bore of the wastegate and of its pipe, which joins the tailpipe behind the turbine";
        branch = 250.0, "mm", 40.0 to 1500.0, "length of the wastegate's pipe: shut, it is a dead end on the tailpipe";
        popoff = 1.0, "", 0.0 to 1.0, "1: a pop-off valve keeps the compressor from surging; 0: none, and it flutters off the pedal";
        cooled = 325.0, "K", 280.0 to 450.0, "charge temperature after the cooler";
        volute = 120.0, "mm", 20.0 to 600.0, "how far the gas goes in the turbine's scroll, which narrows to its nozzles: half its length";
        stator = 0.04, "l", 0.01 to 2.0, "room between the turbine's nozzles and its wheel: the larger, the duller";
        charge = 1200.0, "mm", 100.0 to 5000.0, "length of the pipe from the compressor to the plenum";
    }
    plenum: Plenum, "Plenum and air inlet" {
        volume = 11.0, "l", 0.3 to 60.0, "volume the trumpets draw from (an engine without a turbocharger: its airbox)";
        duct = 1000.0, "mm", 50.0 to 2500.0, "the inlet's mouth to the compressor, or to the airbox";
        bore = 90.0, "mm", 25.0 to 250.0, "bore of that duct where it ends";
        mouth = 150.0, "mm", 25.0 to 350.0, "bore at the inlet's mouth";
        airbox = 8.0, "l", 0.0 to 60.0, "room along that duct: a turbocharged engine's airbox";
        idle = 3.0, "%", 0.2 to 30.0, "how far the throttles stay open with the pedal up";
        throttles = 1.0, "", 0.0 to 1.0, "1: a throttle at each trumpet; 0: none, the load is the fuel's alone";
    }
    fuel: Fuel, "Mixture and burning" {
        lambda = 1.4, "", 0.7 to 2.0, "air against what the fuel needs";
        needs = 14.0, "", 8.0 to 15.5, "mass of air a mass of fuel needs";
        heat = 41.0, "MJ/kg", 25.0 to 46.0, "heat of burning";
        flow = 0.0, "kg/h", 0.0 to 300.0, "most fuel the rules let in (0: no limit)";
        flow_from = 10500.0, "rpm", 1000.0 to 20000.0, "under this speed the limit falls in proportion";
        burnt = 0.97, "", 0.7 to 1.0, "share of the fuel's heat set free";
        middle = 11.0, "deg", -5.0 to 40.0, "half of it has burnt at this angle after top dead centre";
        lasts = 19.0, "deg", 8.0 to 80.0, "from a tenth burnt to nine tenths";
        peaked = 1.7, "", 0.5 to 4.0, "Wiebe's exponent: how late within that it is fastest";
        idle = 5.0, "%", 0.0 to 40.0, "share of full load's fuel with the pedal up, over the idling speed";
        firing = 0.0, "", 0.0 to 16.0, "how many cylinders share that fuel, the rest unfired (0: all do)";
        late = 0.0, "deg", 0.0 to 70.0, "how much later it burns with the pedal up: late is loud in the exhaust and weak on the pistons";
        misses = 0.0, "%", 0.0 to 50.0, "how many of the firings with the pedal up do not light";
    }
    uneven: Uneven, "From one cycle to the next" {
        strength = 5.0, "%", 0.0 to 20.0, "how much a cycle's heat varies";
        timing = 2.0, "deg", 0.0 to 10.0, "how much its middle moves";
        length = 7.0, "%", 0.0 to 40.0, "how much its length varies";
        idle = 3.0, "", 1.0 to 10.0, "all three this many times larger with no load";
        keeps = 0.2, "", -0.5 to 0.9, "how much of a cycle's own is left in the next";
    }
    noise: Noise, "Noise of the flow" {
        valves = 0.12, "", 0.0 to 0.4, "turbulence of the flow through the exhaust valves: the fuzz on each pulse";
        intake = 0.12, "", 0.0 to 0.4, "turbulence of the flow through the intake valves";
        jet = 1.0, "", 0.0 to 10.0, "the exhaust jet's noise against Lighthill's rule";
        inlet = 1.0, "", 0.0 to 10.0, "the air's noise at the inlet's mouth";
        turbine = 0.08, "", 0.0 to 0.4, "turbulence of the flow through the turbine";
        mouth = 0.03, "", 0.0 to 0.3, "turbulence the stream carries out of the tailpipe: the roar under the notes";
        airbox = 0.02, "", 0.0 to 0.3, "turbulence of the air the inlet draws in";
        burning = 0.0, "dB", -60.0 to 20.0, "in a recording's channel: the noise that goes with the burning, against what was fitted to the recordings";
    }
    bangs: Bangs, "Bangs in the exhaust" {
        chance = 60.0, "%", 0.0 to 100.0, "how many of the charges that did not light go off in the hot exhaust";
        share = 10.0, "%", 0.0 to 100.0, "how much of such a charge's fuel is left to do so";
        lasts = 0.7, "ms", 0.1 to 5.0, "how long one takes";
        cools = 0.5, "s", 0.05 to 10.0, "how long after the pedal is up the exhaust stays hot enough";
    }
    structure: Structure, "Sound through the engine's structure" {
        level = 105.0, "dB", 60.0 to 130.0, "at a metre, at full load and the most revs";
        from = 800.0, "Hz", 50.0 to 3000.0, "the structure passes little under this";
        to = 4500.0, "Hz", 500.0 to 12000.0, "nor over this";
        ring = 8.0, "", 1.0 to 40.0, "how long its resonances ring";
        valves = 0.5, "", 0.0 to 2.0, "the valves' seating against the burning";
        rough = 0.6, "", 0.0 to 3.0, "noise of the flame against the blows that drive it";
        gears = 0.3, "", 0.0 to 2.0, "noise of the gears, chains and bearings at the most revs, whatever the load, against the burning";
    }
    whine: Whine, "Turbocharger's whine" {
        compressor = 95.0, "dB", 30.0 to 130.0, "the compressor's tones at a metre from the inlet, at full speed";
        rush = 92.0, "dB", 30.0 to 130.0, "its rush of air, likewise";
        turbine = 90.0, "dB", 30.0 to 130.0, "the turbine's tones at a metre from the tailpipe, at full speed";
    }
    running: Running, "Speeds" {
        idle = 4000.0, "rpm", 500.0 to 6000.0, "idling speed";
        limit = 13000.0, "rpm", 3000.0 to 22000.0, "the limiter cuts in here";
        blip = 0.0, "%", 0.0 to 100.0, "pedal the engine gives itself at a downshift, to match the speeds";
        inertia = 0.02, "kg m2", 0.003 to 0.5, "crank, clutch and what turns with them out of gear";
    }
    place: Place, "Where the sound comes out (from the rear axle's middle on the ground)" {
        tail_x = -0.39, "m", -3.0 to 5.0, "tailpipe's end, forwards";
        tail_y = 0.0, "m", -1.0 to 1.0, "tailpipe's end, to the left";
        tail_z = 0.45, "m", 0.05 to 1.5, "tailpipe's end, over the ground";
        inlet_x = 2.0, "m", -3.0 to 5.0, "air inlet's mouth, forwards";
        inlet_z = 0.93, "m", 0.05 to 1.6, "air inlet's mouth, over the ground";
        block_x = 1.1, "m", -3.0 to 5.0, "middle of the engine, forwards";
        block_z = 0.35, "m", 0.05 to 1.5, "middle of the engine, over the ground";
        cover_x = 1.8, "m", -3.0 to 5.0, "highest point of the body between tailpipe and driver, forwards";
        cover_z = 0.97, "m", 0.0 to 2.0, "that point, over the ground (0: nothing stands between)";
    }
}

impl Spec {
    pub fn cylinders(&self) -> usize {
        self.layout.fires.len()
    }

    /// Exhaust collectors.
    pub fn banks(&self) -> usize {
        self.layout.bank.iter().copied().max().unwrap_or(1)
    }

    pub fn turbocharged(&self) -> bool {
        self.turbo.boost > 0.0
    }

    /// Swept volume of a cylinder (m3).
    pub fn swept(&self) -> f64 {
        0.25 * std::f64::consts::PI * (1e-3 * self.block.bore).powi(2) * 1e-3 * self.block.stroke
    }

    /// An engine of so many cylinders, this bore and stroke (mm) and this
    /// top speed (rpm), what is not told by the usual proportions of
    /// racing engines: valves and pipes by the bore, the pipes' lengths by
    /// the top speed, the valves' timing by the piston's speed.
    pub fn sized(name: &str, fires: Vec<f64>, bank: Vec<usize>, bore: f64, stroke: f64, limit: f64) -> Self {
        let n = fires.len();
        let mut s = Self::plain(name, Layout { bank, longer: vec![0.0; n], richer: vec![0.0; n], nearer: vec![1.0; n], fires });
        let round = |v: f64, to: f64| (v / to).round() * to;
        s.block.bore = bore;
        s.block.stroke = stroke;
        s.block.rod = round(1.85 * stroke + 8.0, 1.0);
        s.running.limit = limit;
        s.running.idle = round(0.14 * limit + 300.0, 50.0);
        // The mean piston speed at the limit says how wild the timing is: 15 m/s a road car's, 25 a racing engine's.
        // The rules are fitted to racing engines of seventy years (Taulbut's data; Bell's for the exhaust).
        let wild = ((stroke * limit / 30_000.0 - 14.0) / 11.0).clamp(0.0, 1.0);
        let mix = |road: f64, race: f64| road + (race - road) * wild;
        let peak = 0.92 * limit;
        s.block.compression = round(mix(10.5, 13.0), 0.1);
        s.block.heat = 1.0;
        s.intake.diameter = round(mix(0.385, 0.415) * bore, 0.5);
        s.exhaust.diameter = round(0.82 * s.intake.diameter, 0.5);
        s.intake.lift = round(mix(0.27, 0.34) * s.intake.diameter, 0.1);
        s.exhaust.lift = round(0.94 * s.intake.lift, 0.1);
        s.intake.opens = round(mix(0.0, 19.0), 1.0);
        s.intake.closes = round(mix(32.0, 64.0), 1.0);
        s.exhaust.opens = round(mix(36.0, 64.0), 1.0);
        s.exhaust.closes = round(mix(0.0, 19.0), 1.0);
        s.intake.flow = round(mix(0.55, 0.62), 0.01);
        s.exhaust.flow = round(mix(0.52, 0.60), 0.01);
        s.intake.pipe = round(1.3 * s.intake.diameter, 0.5);
        s.intake.mouth = round(1.5 * s.intake.diameter, 0.5);
        s.intake.length = round((2.96e6 / peak).clamp(90.0, 420.0), 1.0);
        let primary = (21.6e3 * (180.0 + s.exhaust.opens) / peak).clamp(200.0, 1000.0);
        s.exhaust.primary = round(primary, 5.0);
        s.exhaust.pipe = round((4.0 / std::f64::consts::PI * 2.27 * s.swept() * 1e9 / primary).sqrt(), 0.5);
        let each = (n as f64 / s.banks() as f64).max(1.0);
        s.exhaust.collector = round(s.exhaust.pipe * (0.6 * each).sqrt().max(1.0), 0.5);
        s.exhaust.secondary = round(0.5 * s.exhaust.primary, 5.0);
        s.tailpipe.bore = round(s.exhaust.collector * if s.banks() > 1 { 1.35 } else { 1.0 }, 0.5);
        s.tailpipe.mouth = s.tailpipe.bore;
        s.fuel.lambda = round(mix(0.92, 0.88), 0.01);
        s.fuel.needs = 14.5;
        s.fuel.burnt = 0.95;
        s.fuel.heat = 43.0;
        s.fuel.peaked = 2.0;
        s.fuel.lasts = round(21.5 + 7.0e-4 * limit, 1.0);
        s.fuel.middle = round(mix(12.0, 9.0), 1.0);
        let litres = n as f64 * s.swept() * 1e3;
        s.plenum.volume = round(litres * mix(1.5, 12.0), 0.5).max(0.5);
        s.plenum.bore = round(mix(42.0, 90.0) * litres.sqrt(), 1.0).clamp(40.0, 220.0);
        s.plenum.mouth = round(1.1 * s.plenum.bore, 1.0);
        s.plenum.duct = round(mix(700.0, 350.0), 10.0);
        s.plenum.airbox = 0.0;
        s
    }

    /// Read an engine from its file's text.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut rows: Vec<(usize, String, String, String)> = Vec::new();
        let mut section = String::new();
        for (k, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_string();
            } else if let Some((key, value)) = line.split_once('=') {
                rows.push((k + 1, section.clone(), key.trim().to_string(), value.trim().to_string()));
            } else {
                return Err(format!("line {}: neither a [section] nor a key = value: {line}", k + 1));
            }
        }
        let find = |section: &str, key: &str| rows.iter().find(|r| r.1 == section && r.2 == key);
        let numbers = |row: &(usize, String, String, String)| -> Result<Vec<f64>, String> {
            row.3.split_whitespace().map(|v| v.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("line {}: {} is not a number: {v}", row.0, row.2))).collect()
        };
        let needed = |section: &str, key: &str| -> Result<Vec<f64>, String> {
            numbers(find(section, key).ok_or(format!("an engine needs {key} under [{section}]"))?)
        };
        let fires = needed("layout", "fires")?;
        let n = fires.len();
        if n == 0 || n > 16 || fires.iter().any(|a| !(0.0..720.0).contains(a)) {
            return Err("fires: one to sixteen angles from 0 to under 720".to_string());
        }
        let bank: Vec<usize> = match find("layout", "bank") {
            Some(row) => numbers(row)?.iter().map(|v| *v as usize).collect(),
            None => vec![1; n],
        };
        let most = bank.iter().copied().max().unwrap_or(0);
        if bank.len() != n || (1..=most).any(|b| !bank.contains(&b)) || bank.contains(&0) || most > 4 {
            return Err("bank: for each cylinder the number of its collector, from 1, none left out, four at most".to_string());
        }
        let one = |section: &str, key: &str| -> Result<f64, String> { needed(section, key)?.first().copied().ok_or(format!("{key} has no value")) };
        let mut s = Self::sized("", fires, bank, one("block", "bore")?, one("block", "stroke")?, one("running", "limit")?);
        for row in &rows {
            let (line, section, key, value) = row;
            if section.is_empty() && key == "name" {
                s.name = value.clone();
                continue;
            }
            if section == "layout" {
                let list = match key.as_str() {
                    "fires" | "bank" => continue,
                    "longer" => &mut s.layout.longer,
                    "richer" => &mut s.layout.richer,
                    "nearer" => &mut s.layout.nearer,
                    _ => return Err(format!("line {line}: no such list in [layout]: {key}")),
                };
                let v = numbers(row)?;
                if v.len() != n {
                    return Err(format!("line {line}: {key} needs {n} numbers, one a cylinder"));
                }
                *list = v;
                continue;
            }
            let Some(field) = FIELDS.iter().find(|f| f.section == section && f.name == key) else {
                return Err(format!("line {line}: no such number in [{section}]: {key}"));
            };
            let v = numbers(row)?;
            let [v] = v[..] else { return Err(format!("line {line}: {key} needs one number")) };
            if v < field.low || v > field.high {
                return Err(format!("line {line}: {key} = {v} lies outside {} to {} {}", field.low, field.high, field.unit));
            }
            (field.set)(&mut s, v);
        }
        Ok(s)
    }

    /// The engine as a file's text: every number, with its unit and what
    /// it is.
    pub fn write(&self) -> String {
        let list = |v: &[f64]| v.iter().map(|x| number(*x)).collect::<Vec<_>>().join(" ");
        let mut out = format!("name = {}\n\n[layout]\n", self.name);
        out += &format!("fires = {}    # crank angle each cylinder fires at, deg\n", list(&self.layout.fires));
        out += &format!("bank = {}    # exhaust collector of each\n", self.layout.bank.iter().map(usize::to_string).collect::<Vec<_>>().join(" "));
        out += &format!("longer = {}    # each primary over the common length, mm\n", list(&self.layout.longer));
        out += &format!("richer = {}    # each one's heat over the others', %\n", list(&self.layout.richer));
        out += &format!("nearer = {}    # each one's share of the structure's sound\n", list(&self.layout.nearer));
        for (section, title) in SECTIONS {
            out += &format!("\n# {title}\n[{section}]\n");
            for f in FIELDS.iter().filter(|f| f.section == *section) {
                let unit = if f.unit.is_empty() { String::new() } else { format!("{}; ", f.unit) };
                out += &format!("{} = {}    # {unit}{}\n", f.name, number((f.get)(self)), f.help);
            }
        }
        out
    }
}

/// A number as short as it can be said to six figures.
fn number(v: f64) -> String {
    if v != 0.0 && v.abs() < 1e-3 {
        return format!("{v:.3e}");
    }
    let digits = (5 - v.abs().max(1e-3).log10().floor() as i32).clamp(0, 8) as usize;
    let s = format!("{v:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn six() -> Spec {
        Spec::sized("six", vec![0.0, 240.0, 480.0, 90.0, 330.0, 570.0], vec![1, 1, 1, 2, 2, 2], 80.0, 53.0, 13_000.0)
    }

    #[test]
    fn an_engine_written_and_read_is_the_same() {
        let mut s = six();
        s.turbo.boost = 3.1;
        s.turbo.inertia = 4.2e-5;
        s.layout.longer[2] = -13.5;
        let back = Spec::read(&s.write()).unwrap();
        for f in FIELDS {
            let (a, b) = ((f.get)(&s), (f.get)(&back));
            assert!((a - b).abs() <= 1e-4 * a.abs(), "{}.{}: {a} came back as {b}", f.section, f.name);
        }
        assert_eq!(s.layout, back.layout);
        assert_eq!(s.name, back.name);
    }

    #[test]
    fn a_few_numbers_make_an_engine_within_every_range() {
        for (n, bore, stroke, limit) in [(4, 86.0, 86.0, 7000.0), (6, 80.0, 53.0, 13_000.0), (8, 98.0, 39.75, 18_000.0), (10, 96.0, 41.4, 19_000.0), (1, 100.0, 75.0, 9000.0)] {
            let s = Spec::sized("any", (0..n).map(|k| 720.0 / n as f64 * k as f64).collect(), (0..n).map(|k| 1 + k % if n > 5 { 2 } else { 1 }).collect(), bore, stroke, limit);
            for f in FIELDS {
                let v = (f.get)(&s);
                assert!(v >= f.low && v <= f.high, "{n} cylinders: {}.{} = {v}", f.section, f.name);
            }
        }
    }

    #[test]
    fn what_is_wrong_with_a_file_is_said() {
        let least = "[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000\n";
        assert!(Spec::read(least).is_ok());
        for (extra, says) in [("[block]\nbroe = 3", "no such number"), ("[intake]\nlift = 900", "outside"), ("[intake]\nlift = high", "not a number"), ("[layout]\nlonger = 1", "needs 2 numbers"), ("nonsense", "neither")] {
            let said = Spec::read(&format!("{least}{extra}")).unwrap_err();
            assert!(said.contains(says), "{extra}: {said}");
        }
        assert!(Spec::read("[layout]\nfires = 0").unwrap_err().contains("needs"));
    }
}
