// `sqlx::migrate!` embeds the migration files at compile time; rebuild this
// crate whenever one is added or changed, or new migrations are silently missed.
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
