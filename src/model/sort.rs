//! Sorters nativos do GTK sobre as propriedades do `FileItem`. Usam chaves
//! de ordenação pré-calculadas: ordenar 10.000 itens não chama Rust por
//! comparação.

use super::FileItem;
use gtk::prelude::*;

fn prop(name: &str) -> gtk::PropertyExpression {
    gtk::PropertyExpression::new(FileItem::static_type(), gtk::Expression::NONE, name)
}

/// Pastas primeiro.
pub fn dirs_first() -> gtk::Sorter {
    let s = gtk::NumericSorter::new(Some(prop("is-dir")));
    s.set_sort_order(gtk::SortType::Descending);
    s.upcast()
}

/// Nome com colação de nome de arquivo ("arq2" antes de "arq10").
pub fn by_name() -> gtk::Sorter {
    let s = gtk::StringSorter::new(Some(prop("name")));
    s.set_collation(gtk::Collation::Filename);
    s.set_ignore_case(true);
    s.upcast()
}

pub fn by_number(property: &str) -> gtk::Sorter {
    gtk::NumericSorter::new(Some(prop(property))).upcast()
}

pub fn by_kind() -> gtk::Sorter {
    let s = gtk::StringSorter::new(Some(prop("kind")));
    s.set_collation(gtk::Collation::Unicode);
    s.upcast()
}

/// Pastas primeiro + nome (colunas).
pub fn default_sorter() -> gtk::Sorter {
    let m = gtk::MultiSorter::new();
    m.append(dirs_first());
    m.append(by_name());
    m.upcast()
}
