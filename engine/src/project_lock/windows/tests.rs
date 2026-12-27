use super::*;

#[test]
fn only_a_folder_of_this_account_can_be_made_private() {
    let folder = tempfile::tempdir().unwrap();
    assert!(
        Descriptor::read(folder.path())
            .unwrap()
            .owned_by_this_account()
            .unwrap()
    );

    // The account that owns the files of Windows.
    let other = "O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
    assert!(
        !Descriptor::parse(other)
            .unwrap()
            .owned_by_this_account()
            .unwrap()
    );
}
