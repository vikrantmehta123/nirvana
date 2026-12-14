pub const CHOOSE: &str = include_str!("../../examples/choose.rs");
pub const LAST: &str = include_str!("../../examples/last_use.rs");

pub struct Lesson {
    pub stage: usize,
    pub title: &'static str,
    pub anchor: &'static str,
}
pub const TOUR: &[Lesson] = &[
    Lesson {
        stage: 0,
        anchor: "fn choose",
        title: "One lifetime, two inputs",
    },
    Lesson {
        stage: 1,
        anchor: "println!",
        title: "Open the macro",
    },
    Lesson {
        stage: 2,
        anchor: ") ->",
        title: "Resolve the names",
    },
    Lesson {
        stage: 3,
        anchor: "let picked",
        title: "See implicit borrows",
    },
    Lesson {
        stage: 4,
        anchor: "if prefer_first",
        title: "Read a MIR point",
    },
    Lesson {
        stage: 5,
        anchor: "if prefer_first",
        title: "Take a branch",
    },
    Lesson {
        stage: 7,
        anchor: "        first",
        title: "Why both inputs matter",
    },
    Lesson {
        stage: 6,
        anchor: "let picked",
        title: "Trace a loan in main",
    },
    Lesson {
        stage: 6,
        anchor: "let view",
        title: "Find the last use",
    },
    Lesson {
        stage: 4,
        anchor: "word.push",
        title: "Try the rule yourself",
    },
];

impl Lesson {
    pub fn line(&self, source: &str) -> Option<usize> {
        source
            .lines()
            .position(|s| s.contains(self.anchor))
            .map(|n| n + 1)
    }
}
