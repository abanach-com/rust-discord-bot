fn main() {
    // SQLx embeds migrations in the binary. Track newly added files as well as edited SQL.
    println!("cargo:rerun-if-changed=migrations");
}
