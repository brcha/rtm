use super::*;

const PARENT: &str = "00000000-0000-0000-0000-000000000001";
const CHILD: &str = "00000000-0000-0000-0000-000000000002";
const OTHER: &str = "00000000-0000-0000-0000-000000000003";
const SEED: Uuid = Uuid::from_u128(0x9f1c_2b7a_4d3e_4a10_8c55_6e2f_b109_d4a7);
const SECOND_SEED: Uuid = Uuid::from_u128(0x2d7e_91c4_b05a_4f3d_9a21_774e_c8d0_6b15);

/// Pushes the lines as loaded: `add_item` would stamp creation dates on them.
fn library(lines: &[impl AsRef<str>]) -> TodoLibrary {
    let mut lib = TodoLibrary::new("dummy.txt".to_string());
    lib.items
        .extend(lines.iter().map(|line| line.as_ref().parse().unwrap()));
    lib
}

fn lines(lib: &TodoLibrary) -> Vec<String> {
    lib.items.iter().map(ToString::to_string).collect()
}

fn uuid(text: &str) -> Uuid {
    text.parse().unwrap()
}

fn three_levels() -> TodoLibrary {
    library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Vacuum uuid:{CHILD} sub:{PARENT}"),
        format!("Empty the bag sub:{CHILD}"),
    ])
}

#[test]
fn the_next_occurrence_gets_open_copies_of_the_sub_items() {
    let today = Local::now().date_naive();
    let original = [
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Vacuum sub:{PARENT}"),
        format!("x 2026-01-05 Dust sub:{PARENT}"),
    ];
    let mut lib = library(&original);
    assert_eq!(
        lib.complete_item_seeded(0, SEED),
        Some(Completion {
            completed: vec![0, 1],
            next: vec![3]
        })
    );
    let [completed, vacuum, dust, next, vacuum_copy, dust_copy] = lib.items.as_slice() else {
        panic!("three added items: {:?}", lines(&lib));
    };
    assert_eq!(completed.uuid, Some(uuid(PARENT)));
    assert_eq!(vacuum.to_string(), format!("x {today} {}", original[1]));
    assert_eq!(dust.to_string(), original[2]);
    assert!(next.uuid.is_some());
    assert_ne!(next.uuid, completed.uuid);
    assert_ne!(next.uuid, Some(SEED));
    assert_eq!(vacuum_copy.description, "Vacuum");
    assert_eq!(dust_copy.description, "Dust");
    for copy in [vacuum_copy, dust_copy] {
        assert!(!copy.done);
        assert_eq!(copy.sub, next.uuid);
        assert_eq!(copy.uuid, None);
        assert_eq!(copy.creation_date, Some(today));
        assert_eq!(copy.completion_date, None);
    }
}

#[test]
fn every_level_is_linked_under_new_uuids() {
    let mut lib = three_levels();
    lib.complete_item_seeded(0, SEED);
    let [_, _, _, next, vacuum, bag] = lib.items.as_slice() else {
        panic!("three added items: {:?}", lines(&lib));
    };
    assert_eq!(vacuum.sub, next.uuid);
    assert_eq!(bag.sub, vacuum.uuid);
    assert_eq!(bag.uuid, None);
    assert_ne!(next.uuid, vacuum.uuid);
    for new in [next.uuid, vacuum.uuid] {
        assert!(new.is_some_and(|new| new != uuid(PARENT) && new != uuid(CHILD)));
    }
}

#[test]
fn a_copy_without_sub_items_gets_no_uuid() {
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Vacuum uuid:{CHILD} sub:{PARENT}"),
    ]);
    lib.complete_item_seeded(0, SEED);
    let [_, _, _, copy] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(copy.uuid, None);
    assert!(!copy.to_string().contains("uuid:"), "{copy}");
}

#[test]
fn a_sub_item_written_before_its_parent_is_copied() {
    let mut lib = library(&[
        format!("Vacuum sub:{PARENT}"),
        format!("Clean the house rec:1w uuid:{PARENT}"),
    ]);
    lib.complete_item_seeded(1, SEED);
    let [_, _, next, copy] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(copy.description, "Vacuum");
    assert_eq!(copy.sub, next.uuid);
}

#[test]
fn items_outside_the_tree_are_neither_copied_nor_changed() {
    let original = [
        "Buy milk".to_string(),
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Garden uuid:{OTHER}"),
        format!("Water the plants sub:{OTHER}"),
        format!("Orphan sub:{CHILD}"),
        format!("Vacuum sub:{PARENT}"),
    ];
    let mut lib = library(&original);
    lib.complete_item_seeded(1, SEED);
    let after = lines(&lib);
    assert_eq!(after[0], original[0]);
    assert_eq!(after[2..5], original[2..5]);
    let today = Local::now().date_naive();
    assert_eq!(after[5], format!("x {today} {}", original[5]));
    let [.., next, copy] = lib.items.as_slice() else {
        panic!("added items: {after:?}");
    };
    assert_eq!(lib.items.len(), original.len() + 2);
    assert_eq!(copy.description, "Vacuum");
    assert_eq!(copy.sub, next.uuid);
}

#[test]
fn a_copy_keeps_its_line_and_reads_back_as_written() {
    let today = Local::now().date_naive();
    let in_a_week = today + Duration::weeks(1);
    let mut lib = library(&[
        format!("Clean the house due:{today} rec:1w uuid:{PARENT}"),
        format!("x 2026-01-06 2026-01-05 Vacuum +home @den sub:{PARENT} due:{today} pri:B"),
        format!("x 2026-01-05 Dust sub:{PARENT}"),
        format!("x (C) 2026-01-05 Mop sub:{PARENT}"),
    ]);
    lib.complete_item_seeded(0, SEED);
    let new = lib.items[4].uuid.unwrap();
    assert_eq!(
        lines(&lib)[5..],
        [
            format!("(B) {today} Vacuum +home @den sub:{new} due:{in_a_week}"),
            format!("{today} Dust sub:{new}"),
            format!("(C) {today} Mop sub:{new}"),
        ]
    );
    // rtmapp finds the item of a later change by equality with what it reads from the file.
    for item in &lib.items[4..] {
        assert_eq!(*item, item.to_string().parse::<TodoItem>().unwrap());
    }
}

#[test]
fn deleting_either_occurrence_takes_only_its_own_tree() {
    let mut lib = three_levels();
    lib.complete_item_seeded(0, SEED);
    let items = lib.items.clone();
    let mut without_next = lib.clone();
    assert_eq!(without_next.remove_item(3), Some(items[3..].to_vec()));
    assert_eq!(without_next.items, items[..3]);
    assert_eq!(lib.remove_item(0), Some(items[..3].to_vec()));
    assert_eq!(lib.items, items[3..]);
}

#[test]
fn a_recurring_sub_item_is_copied_once_with_its_recurrence() {
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Water the plants rec:1d sub:{PARENT}"),
    ]);
    lib.complete_item_seeded(0, SEED);
    let [_, original, _, copy] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(copy.description, original.description);
    assert_eq!(copy.recurrence, original.recurrence);
    assert!(copy.recurrence.is_some());
}

#[test]
fn the_copies_dates_move_as_the_parents_date_moves() {
    for (parent, sub, expected) in [
        // Strict: by the interval.
        (
            "rec:+1w due:2026-01-10",
            "due:2026-01-08 t:2026-01-07",
            "due:2026-01-15 t:2026-01-14",
        ),
        // Only a threshold date.
        ("rec:+2d t:2026-01-05", "due:2026-01-10", "due:2026-01-12"),
        // No date to move by.
        ("rec:1w", "due:2026-01-10", "due:2026-01-10"),
        // No date to move.
        ("rec:+1w due:2026-01-10", "", ""),
    ] {
        let mut lib = library(&[
            format!("Parent {parent} uuid:{PARENT}"),
            format!("Sub {sub} sub:{PARENT}"),
        ]);
        lib.complete_item_seeded(0, SEED);
        let copy = &lib.items[3];
        let expected: TodoItem = format!("Sub {expected}").parse().unwrap();
        assert_eq!(
            (copy.due, copy.threshold),
            (expected.due, expected.threshold),
            "{parent} with {sub}"
        );
    }
}

#[test]
fn the_copies_of_an_overdue_parent_keep_their_distance_to_its_due_date() {
    let today = Local::now().date_naive();
    let ago = |days| today - Duration::days(days);
    let mut lib = library(&[
        format!("Clean the house due:{} rec:1w uuid:{PARENT}", ago(3)),
        format!("Vacuum due:{} t:{} sub:{PARENT}", ago(5), ago(6)),
    ]);
    lib.complete_item_seeded(0, SEED);
    let [_, _, next, copy] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(next.due, Some(today + Duration::weeks(1)));
    assert_eq!(copy.due, Some(today + Duration::days(5)));
    assert_eq!(copy.threshold, Some(today + Duration::days(4)));
}

#[test]
fn the_same_seed_makes_the_same_uuids_even_when_the_tree_gained_an_item() {
    let mut first = three_levels();
    let mut again = three_levels();
    let mut grown = three_levels();
    grown
        .items
        .insert(1, format!("Mop sub:{PARENT}").parse().unwrap());
    for lib in [&mut first, &mut again, &mut grown] {
        lib.complete_item_seeded(0, SEED);
    }
    assert_eq!(first, again);
    for item in &first.items {
        assert!(grown.items.contains(item), "{item}");
    }
}

#[test]
fn another_seed_makes_other_uuids_for_the_same_item() {
    let mut lib = three_levels();
    lib.complete_item_seeded(0, SEED);
    lib.uncomplete_item(0);
    lib.complete_item_seeded(0, SECOND_SEED);
    assert_ne!(lib.items[6].uuid, lib.items[3].uuid);
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
}

#[test]
fn an_unseeded_completion_links_the_copies_to_the_added_items() {
    let mut lib = three_levels();
    lib.complete_item(0);
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
    let added = &lib.items[3..];
    for copy in &added[1..] {
        assert!(
            added
                .iter()
                .any(|item| item.uuid.is_some() && item.uuid == copy.sub),
            "{copy}"
        );
    }
}

#[test]
fn a_link_cycle_is_copied_once() {
    let mut lib = library(&[
        format!("A rec:1w uuid:{PARENT} sub:{OTHER}"),
        format!("B uuid:{CHILD} sub:{PARENT}"),
        format!("C uuid:{OTHER} sub:{CHILD}"),
    ]);
    lib.complete_item_seeded(0, SEED);
    let [_, _, _, next, b, c] = lib.items.as_slice() else {
        panic!("three added items: {:?}", lines(&lib));
    };
    assert_eq!(next.sub, None);
    assert_eq!(b.sub, next.uuid);
    assert_eq!(c.sub, b.uuid);
    assert_eq!(c.uuid, None);
}

#[test]
fn only_a_recurring_item_with_sub_items_gets_copies() {
    let not_recurring = [
        format!("Clean the house uuid:{PARENT}"),
        format!("Vacuum sub:{PARENT}"),
    ];
    let mut lib = library(&not_recurring);
    assert_eq!(
        lib.complete_item_seeded(0, SEED),
        Some(Completion {
            completed: vec![0, 1],
            next: vec![]
        })
    );
    let today = Local::now().date_naive();
    assert_eq!(
        lines(&lib)[1..],
        [format!("x {today} {}", not_recurring[1])]
    );

    let mut lib = library(&["Water the plants rec:1w"]);
    assert_eq!(
        lib.complete_item_seeded(0, SEED),
        Some(Completion {
            completed: vec![0],
            next: vec![1]
        })
    );
    let [_, next] = lib.items.as_slice() else {
        panic!("one added item: {:?}", lines(&lib));
    };
    assert_eq!((next.uuid, next.sub), (None, None));
}

/// Completes the item at `index`, checking that no uuid got repeated.
fn complete(lib: &mut TodoLibrary, index: usize) -> Completion {
    let completion = lib.complete_item_seeded(index, SEED).unwrap();
    assert_eq!(lib.repeated_uuids(), Vec::<Vec<usize>>::new());
    completion
}

#[test]
fn a_recurring_sub_item_completed_with_its_parent_is_copied_instead_of_recurring_alone() {
    // The sub-item is written first: the parent still has to be taken first.
    let mut lib = library(&[
        format!("Water the plants rec:1d uuid:{CHILD} sub:{PARENT}"),
        format!("Fill the can sub:{CHILD}"),
        format!("Clean the house rec:1w uuid:{PARENT}"),
    ]);
    let completion = complete(&mut lib, 2);
    assert_eq!(completion.completed, [0, 1, 2]);
    assert_eq!(completion.next, [3]);
    let [water, _, _, next, water_copy, can_copy] = lib.items.as_slice() else {
        panic!("three added items: {:?}", lines(&lib));
    };
    assert_eq!(water_copy.description, "Water the plants");
    assert_eq!(water_copy.recurrence, water.recurrence);
    assert_eq!(water_copy.sub, next.uuid);
    assert_eq!(can_copy.sub, water_copy.uuid);
}

#[test]
fn a_recurring_item_deeper_in_the_tree_is_copied_instead_of_recurring_alone() {
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Garden uuid:{CHILD} sub:{PARENT}"),
        format!("Water the plants rec:1d sub:{CHILD}"),
    ]);
    let completion = complete(&mut lib, 0);
    assert_eq!(completion.next, [3]);
    assert_eq!(lib.items.len(), 6, "{:?}", lines(&lib));
}

#[test]
fn an_earlier_occurrence_is_not_copied_nor_anything_below_it() {
    let original = [
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Garden uuid:{CHILD} sub:{PARENT}"),
        format!("x 2026-01-05 Water the plants rec:1d uuid:{OTHER} sub:{CHILD}"),
        format!("Fill the can sub:{OTHER}"),
    ];
    let mut lib = library(&original);
    let completion = complete(&mut lib, 0);
    assert_eq!(completion.completed, [0, 1, 3]);
    assert_eq!(completion.next, [4]);
    let [.., next, garden] = lib.items.as_slice() else {
        panic!("added items: {:?}", lines(&lib));
    };
    assert_eq!(lib.items.len(), 6, "{:?}", lines(&lib));
    assert_eq!(garden.sub, next.uuid);
    // Nothing that is copied links to it.
    assert_eq!(garden.uuid, None);

    let mut lib = library(&original);
    lib.items.push(format!("Rake sub:{CHILD}").parse().unwrap());
    complete(&mut lib, 0);
    let [.., next, garden, rake] = lib.items.as_slice() else {
        panic!("added items: {:?}", lines(&lib));
    };
    assert_eq!(lib.items.len(), 8, "{:?}", lines(&lib));
    assert_eq!(garden.sub, next.uuid);
    assert!(garden.uuid.is_some());
    assert_eq!(rake.sub, garden.uuid);
}

#[test]
fn an_earlier_occurrence_and_its_next_one_are_copied_once() {
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("x 2026-01-05 Water the plants rec:1d sub:{PARENT}"),
        format!("Water the plants rec:1d sub:{PARENT}"),
    ]);
    let completion = complete(&mut lib, 0);
    assert_eq!(completion.next, [3]);
    let [_, _, _, _, copy] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(copy.description, "Water the plants");
    assert!(!copy.done);
}

#[test]
fn an_open_recurring_item_below_an_earlier_occurrence_recurs_on_its_own() {
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("x 2026-01-05 Water the plants rec:1d uuid:{CHILD} sub:{PARENT}"),
        format!("Fill the can rec:1d sub:{CHILD}"),
    ]);
    let completion = complete(&mut lib, 0);
    assert_eq!(completion.completed, [0, 2]);
    assert_eq!(completion.next, [3, 4]);
    let [_, _, _, house, can] = lib.items.as_slice() else {
        panic!("two added items: {:?}", lines(&lib));
    };
    assert_eq!(house.uuid, None);
    assert_eq!(can.description, "Fill the can");
    assert_eq!(can.sub, None);
}

#[test]
fn two_recurring_items_on_one_cycle_get_one_next_occurrence() {
    // The item of the call leads, whichever of the two the file has first.
    for (index, description) in [(0, "A"), (1, "B")] {
        let mut lib = library(&[
            format!("A rec:1w uuid:{PARENT} sub:{CHILD}"),
            format!("B rec:1d uuid:{CHILD} sub:{PARENT}"),
        ]);
        let completion = complete(&mut lib, index);
        assert_eq!(completion.completed, [0, 1]);
        assert_eq!(completion.next, [2]);
        let [_, _, next, copy] = lib.items.as_slice() else {
            panic!("two added items: {:?}", lines(&lib));
        };
        assert_eq!(next.description, description);
        assert_eq!(copy.sub, next.uuid);
    }
}

#[test]
fn a_copy_of_a_completed_sub_item_is_taken_from_its_open_line() {
    let today = Local::now().date_naive();
    let mut lib = library(&[
        format!("Clean the house rec:1w uuid:{PARENT}"),
        format!("Mop sub:{PARENT} pri:B"),
    ]);
    complete(&mut lib, 0);
    let new = lib.items[2].uuid.unwrap();
    assert_eq!(lines(&lib)[3], format!("{today} Mop sub:{new} pri:B"));
}

#[test]
fn the_same_seed_writes_the_same_list_for_a_tree_with_several_next_occurrences() {
    let tree = [
        format!("Clean the house uuid:{PARENT}"),
        format!("Water the plants rec:1d uuid:{CHILD} sub:{PARENT}"),
        format!("Fill the can sub:{CHILD}"),
        format!("Mop rec:1w uuid:{OTHER} sub:{PARENT}"),
        format!("Wring the mop sub:{OTHER}"),
    ];
    let mut first = library(&tree);
    let mut again = library(&tree);
    for lib in [&mut first, &mut again] {
        // Each next occurrence is followed by its copy, which `next` does not list.
        assert_eq!(complete(lib, 0).next, [5, 7]);
    }
    assert!(first.items[5].uuid.is_some() && first.items[7].uuid.is_some());
    assert_eq!(lines(&first), lines(&again));
}
