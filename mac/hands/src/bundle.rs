//! What an app or an extension says of itself, in the files it comes with.

use std::fs;
use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSPropertyListReadOptions, NSPropertyListSerialization, NSString, ns_string,
};

pub type Table = Retained<NSDictionary<NSString, AnyObject>>;

pub fn info(bundle: &Path) -> Option<Table> {
    dictionary(&bundle.join("Contents/Info.plist"))
}

/// What a file of the bundle says in each language, such as "InfoPlist" for
/// what it calls itself.
pub fn translations(bundle: &Path, file: &str) -> Vec<Table> {
    // A framework has them right in it.
    let folders = ["Contents/Resources", "Resources"].map(|folder| bundle.join(folder));
    let Some(resources) = folders.into_iter().find(|folder| folder.is_dir()) else {
        return Vec::new();
    };
    // Those of the system have one file for all languages, others have one in
    // a folder for each.
    let whole = dictionary(&resources.join(format!("{file}.loctable"))).map(|whole| {
        let languages = whole.to_vecs().1;
        languages.into_iter().filter_map(as_table).collect()
    });
    whole.unwrap_or_else(|| {
        let folders = fs::read_dir(resources).into_iter().flatten().flatten();
        let languages = folders.map(|entry| entry.path().join(format!("{file}.strings")));
        languages.filter_map(|file| dictionary(&file)).collect()
    })
}

/// What the user sees, and what the file is called without it.
pub fn names(table: &Table) -> impl Iterator<Item = String> {
    let keys = [ns_string!("CFBundleDisplayName"), ns_string!("CFBundleName")];
    keys.into_iter().filter_map(|key| text(table, key))
}

pub fn text(table: &Table, key: &NSString) -> Option<String> {
    let value = table.objectForKey(key)?;
    Some(value.downcast_ref::<NSString>()?.to_string())
}

pub fn table(table: &Table, key: &NSString) -> Option<Table> {
    as_table(table.objectForKey(key)?)
}

pub fn tables(table: &Table, key: &NSString) -> Vec<Table> {
    let value = table.objectForKey(key);
    let list = value.and_then(|value| value.downcast::<NSArray>().ok());
    list.into_iter()
        .flat_map(|list| list.to_vec())
        .filter_map(as_table)
        .collect()
}

fn dictionary(file: &Path) -> Option<Table> {
    let data = NSData::with_bytes(&fs::read(file).ok()?);
    let options = NSPropertyListReadOptions::empty();
    // SAFETY: nobody wants to know the format, so there is no pointer.
    let read = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(&data, options, std::ptr::null_mut())
    };
    as_table(read.ok()?)
}

fn as_table(value: Retained<AnyObject>) -> Option<Table> {
    let table = value.downcast::<NSDictionary>().ok()?;
    // SAFETY: the keys of a dictionary in a file are strings, and every
    // value is some object.
    Some(unsafe { Retained::cast_unchecked(table) })
}
