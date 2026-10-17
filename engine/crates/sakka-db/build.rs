fn main() {
    // sqlx::migrate! tracks existing files, but Cargo must also notice additions.
    println!("cargo:rerun-if-changed=migrations-sqlite");
    println!("cargo:rerun-if-changed=migrations-pg");
    println!("cargo:rerun-if-changed=firewall-migrations-sqlite");
    println!("cargo:rerun-if-changed=firewall-migrations-pg");
}
