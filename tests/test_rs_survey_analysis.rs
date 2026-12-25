// ! Calculating stats manually to make sure they are 100% correct

#![cfg(not(feature = "datamap-only"))]

use std::{env, sync::LazyLock};

use polars::{frame::row::Row, prelude::*};
use triple_s::{
    AnalysisOptions,
    Datamap,
    LabelOptions,
    Question,
    QuestionOptions,
    QuestionType,
    Survey,
    SurveyData,
};

fn dummy_survey_questions() -> Vec<Question> {
    vec![
        QuestionOptions::new("Q1")
            .with_question_type(QuestionType::Single)
            .add_code(AnyValue::UInt32(1), Some("Yes"), None, None)
            .add_code(AnyValue::UInt32(2), Some("No"), None, None)
            .add_code(AnyValue::UInt32(3), Some("Maybe"), None, None)
            .finish()
            .unwrap(),
        QuestionOptions::new("Q2")
            .with_question_type(QuestionType::Multiple)
            .add_code(AnyValue::UInt32(1), Some("Cola"), None, None)
            .add_code(AnyValue::UInt32(2), Some("Pepsi"), None, None)
            .add_code(AnyValue::UInt32(3), Some("Bigga"), None, None)
            .finish()
            .unwrap(),
    ]
}

fn dummy_survey_data() -> LazyFrame {
    let mut df = df! {
        "Q1" => [1 as u32, 2, 2, 3, 3, 3],
    }
    .unwrap();

    let q2 = [
        Series::new("".into(), &[1 as u32, 3]),
        Series::new("".into(), &[2 as u32, 2, 3, 3, 3]),
        Series::new("".into(), &[] as &[u32]),
        Series::new("".into(), &[2 as u32, 2, 3]),
        Series::new("".into(), &[2 as u32, 3]),
        Series::new("".into(), &[1 as u32, 1, 3]),
    ];

    df.with_column(Series::new("Q2".into(), &q2).into())
        .unwrap();

    df.lazy()
}

static DUMMY_TEST_SURVEY: LazyLock<Survey> = LazyLock::new(|| {
    let mut datamap = Datamap::empty();
    datamap.add_questions(dummy_survey_questions());

    let data = SurveyData::from_lazyframe(dummy_survey_data()).unwrap();
    Survey::new(datamap, data).unwrap()
});

fn dummy_test_survey() -> &'static Survey {
    &DUMMY_TEST_SURVEY
}

fn row_to_vec(row: Row<'_>) -> Vec<String> {
    row.0
        .into_iter()
        .map(|val| val.str_value().to_string())
        .collect()
}

#[test]
fn test_question_data_value_counts_single_choice() {
    let q1 = dummy_test_survey().get_question_data("Q1").unwrap();
    let stats = q1.value_counts(false, LabelOptions::new()).unwrap();

    let row = stats.get_row(0).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Total")); // label
    assert_eq!(row[1], AnyValue::UInt32(6)); // value

    let row = stats.get_row(1).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Yes")); // label
    assert_eq!(row[1], AnyValue::UInt32(1)); // value

    let row = stats.get_row(2).unwrap().0;
    assert_eq!(row[0], AnyValue::String("No")); // label
    assert_eq!(row[1], AnyValue::UInt32(2)); // value

    let row = stats.get_row(3).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Maybe")); // label
    assert_eq!(row[1], AnyValue::UInt32(3)); // value
}

#[test]
fn test_question_data_value_counts_multi_choice() {
    let q2 = dummy_test_survey().get_question_data("Q2").unwrap();
    let stats = q2.value_counts(false, LabelOptions::new()).unwrap();

    // println!("{:?}", stats);
    let row = stats.get_row(0).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Total")); // label
    assert_eq!(row[1], AnyValue::UInt32(6)); // value

    let row = stats.get_row(1).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Cola")); // label
    assert_eq!(row[1], AnyValue::UInt32(3)); // value

    let row = stats.get_row(2).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Pepsi")); // label
    assert_eq!(row[1], AnyValue::UInt32(5)); // value

    let row = stats.get_row(3).unwrap().0;
    assert_eq!(row[0], AnyValue::String("Bigga")); // label
    assert_eq!(row[1], AnyValue::UInt32(7)); // value
}

#[test]
fn test_survey_crosstab_single_code_as_row() {
    let stats = dummy_test_survey()
        .crosstab(
            AnalysisOptions {
                question_name: "Q1",
                columns: &["Q2"],
                normalise: false,
            },
            LabelOptions::new(),
        )
        .unwrap();

    unsafe {
        env::set_var("POLARS_FMT_MAX_ROWS", "-1");
        env::set_var("POLARS_FMT_MAX_COLS", "-1");
        env::set_var("POLARS_FMT_STR_LEN", "640");
        env::set_var("POLARS_TABLE_WIDTH", "640");
    };
    let og_df = dummy_survey_data().collect().unwrap();
    println!("OG Dataframe:\n{:?}", og_df);

    assert_eq!(
        row_to_vec(stats.get_row(0).unwrap()),
        vec!["Total", "6", "3", "5", "7"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(1).unwrap()),
        vec!["Yes", "1", "1", "0", "1"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(2).unwrap()),
        vec!["No", "2", "0", "2", "3"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(3).unwrap()),
        vec!["Maybe", "3", "2", "3", "3"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );
}

#[test]
fn test_survey_crosstab_multi_code_as_row() {
    unsafe {
        env::set_var("POLARS_FMT_MAX_ROWS", "-1");
        env::set_var("POLARS_FMT_MAX_COLS", "-1");
        env::set_var("POLARS_FMT_STR_LEN", "640");
        env::set_var("POLARS_TABLE_WIDTH", "640");
    };

    // let data = dummy_survey_data()
    //     .explode(
    //         col("Q2").into_selector().unwrap(),
    //         ExplodeOptions {
    //             empty_as_null: false,
    //             keep_nulls: false,
    //         },
    //     )
    //     .collect()
    //     .unwrap()
    //     .sort([PlSmallStr::from_static("Q2")], SortMultipleOptions::new())
    //     .unwrap();
    // println!("Original data:\n{:?}", data);

    let stats = dummy_test_survey()
        .crosstab(
            AnalysisOptions {
                question_name: "Q2",
                columns: &["Q1"],
                normalise: false,
            },
            LabelOptions::new(),
        )
        .unwrap();


    assert_eq!(
        row_to_vec(stats.get_row(0).unwrap()),
        vec!["Total", "6", "1", "2", "3"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(1).unwrap()),
        vec!["Cola", "3", "1", "0", "2"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(2).unwrap()),
        vec!["Pepsi", "5", "0", "2", "3"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );

    assert_eq!(
        row_to_vec(stats.get_row(3).unwrap()),
        vec!["Bigga", "7", "1", "3", "3"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );
}
