//! Eigene Anordnung der Oberfläche: Reihenfolge der Gruppen im Menüband, Seite und Breite der Felder, Menü links.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Layout {
    /// je Bereich und Reiter die Namen der Gruppen in eigener Reihenfolge
    pub gruppen: BTreeMap<String, Vec<String>>,
    pub baum_rechts: bool,
    pub feld_links: bool,
    /// Breiten, die von Hand gezogen wurden
    pub breiten: BTreeMap<String, f32>,
    /// Menü links ausgeklappt
    pub menue: bool,
}

static L: Mutex<Option<Layout>> = Mutex::new(None);

fn datei() -> Option<std::path::PathBuf> {
    crate::backup::config_dirs().into_iter().find(|d| d.0 == "SpanCAM").map(|d| d.1.join("layout.json"))
}

pub fn lesen() -> Layout {
    let mut l = L.lock().unwrap_or_else(|e| e.into_inner());
    l.get_or_insert_with(|| datei().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()).clone()
}

pub fn aendern(f: impl FnOnce(&mut Layout)) {
    let mut n = lesen();
    f(&mut n);
    let mut l = L.lock().unwrap_or_else(|e| e.into_inner());
    if l.as_ref() == Some(&n) {
        return;
    }
    if let Some(p) = datei() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string_pretty(&n).unwrap_or_default());
    }
    *l = Some(n);
}

/// Gruppen in eigener Reihenfolge. Neue, die noch niemand verschoben hat, bleiben hinter ihrer Nachbarin.
pub fn ordnen(da: &[String], eigen: &[String]) -> Vec<String> {
    let mut o: Vec<String> = eigen.iter().filter(|n| da.contains(n)).cloned().collect();
    for (i, n) in da.iter().enumerate() {
        if o.contains(n) {
            continue;
        }
        let vor = da[..i].iter().rev().find_map(|v| o.iter().position(|x| x == v));
        o.insert(vor.map_or(0, |k| k + 1), n.clone());
    }
    o
}

/// `name` vor die Stelle `ziel` der jetzigen Reihenfolge setzen. Gruppen, die gerade nicht zu sehen sind, bleiben gemerkt.
pub fn verschieben(jetzt: &[String], eigen: &[String], name: &str, ziel: usize) -> Vec<String> {
    let Some(von) = jetzt.iter().position(|n| n == name) else { return eigen.to_vec() };
    let mut o = jetzt.to_vec();
    let n = o.remove(von);
    o.insert(if ziel > von { ziel - 1 } else { ziel }.min(o.len()), n);
    ordnen_alle(&o, eigen)
}

fn ordnen_alle(neu: &[String], alt: &[String]) -> Vec<String> {
    let mut o = neu.to_vec();
    for (i, n) in alt.iter().enumerate() {
        if !o.contains(n) {
            let vor = alt[..i].iter().rev().find_map(|v| o.iter().position(|x| x == v));
            o.insert(vor.map_or(0, |k| k + 1), n.clone());
        }
    }
    o
}

#[test]
fn group_order() {
    let l = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    assert_eq!(ordnen(&l("a b c d"), &[]), l("a b c d"));
    assert_eq!(ordnen(&l("a b c d"), &l("c a")), l("c d a b"));
    assert_eq!(ordnen(&l("a b"), &l("c b a")), l("b a"));
    assert_eq!(verschieben(&l("a b c"), &[], "a", 3), l("b c a"));
    assert_eq!(verschieben(&l("a b c"), &[], "c", 0), l("c a b"));
    assert_eq!(verschieben(&l("a b c"), &[], "b", 1), l("a b c"));
    // eine Gruppe, die gerade fehlt, behält ihren Platz
    assert_eq!(verschieben(&l("a c"), &l("a x c"), "c", 0), l("c a x"));
}
