//! Corresponds to the `<record>` node and its contents. The main content is the [`Record`] struct, which collects of all questions in a survey.

#[cfg(feature = "pyo3")]
use std::str::FromStr;
#[cfg(not(feature = "datamap-only"))]
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

use anyhow::{Context, Result};
#[cfg(not(feature = "datamap-only"))]
use indicatif::{ProgressBar, ProgressIterator, ProgressStyle};
use parking_lot::{ArcRwLockReadGuard, RawRwLock, RwLockReadGuard, RwLockWriteGuard};
#[cfg(not(feature = "datamap-only"))]
use polars::{frame::row::Row, prelude::*};
#[cfg(feature = "pyo3")]
use pyo3::{
    exceptions,
    prelude::*,
    types::{PyDict, PySlice, PyTuple},
    IntoPyObjectExt,
};
use quick_xml::Writer;
#[cfg(not(feature = "datamap-only"))]
use rayon::prelude::*;
use strum::{EnumIter, EnumString};

#[cfg(feature = "pyo3")]
use crate::utils::{extract_indicies, get_type_name, normalize_py_index, py_value_error};
#[cfg(not(feature = "datamap-only"))]
use crate::{datamap::parsing::ResponseParser, error, utils::TextReader};
use crate::{
    error::InvalidArg,
    prelude::{DeepCopy, Flag},
    utils::{lock_it_up, ArcLock},
    Question,
};

/// Flags that collects all allowed values of `format` attribute of a `<record>`
/// element. This is used to indicate types of the data the current datamap file
/// binds to.
///
/// Introduced in triple-s 2.0
#[cfg_attr(feature = "pyo3", pyclass(from_py_object))]
#[derive(Debug, EnumString, PartialEq, Default, Clone, Eq, EnumIter)]
pub enum DataFormat {
    /// Supported from sss 2.0 onwards.
    /// the data representation is comma separated values, using one field
    /// for each variable, with data values similar to the fixed format. Note
    /// that for data in csv format the position element refers to the
    /// field number.
    #[strum(serialize = "csv")]
    Csv,

    /// The data representation is fixed format fields.
    /// Basically `.asc` text file that formatted bit like csv but without any
    /// column header.
    #[default]
    #[strum(serialize = "fixed")]
    Fixed,
}

impl Flag for DataFormat {
    /// format flag into string,,,
    fn to_string(&self) -> String {
        match self {
            Self::Csv => "csv".into(),
            Self::Fixed => "fixed".into(),
        }
    }
}

impl DeepCopy for DataFormat {
    #[doc = include_str!("../doc/rs_deep_copy_impl.md")]
    fn deepcopy(&self) -> Self {
        self.clone()
    }
}

#[cfg(not(feature = "datamap-only"))]
impl DataFormat {
    /// Create new instance from path given
    pub(crate) fn from_path(path: &Path) -> Result<Self, InvalidArg> {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("asc") => Ok(Self::Fixed),
            Some("csv") => Ok(Self::Csv),
            _ => Err(InvalidArg::new(format!(
                "Invalid file type: Expect '.csv' or '.asc' file, got: {}",
                path.display()
            ))),
        }
    }
}

/// Content of a datamap, corresponds to the `<record>` node of a triple-s xml.
#[cfg_attr(
    feature = "pyo3",
    pyclass(module = "triple_s", name = "Record", skip_from_py_object)
)]
#[derive(Debug, Default, Clone)]
pub struct Record {
    id: char,
    skip: Option<String>,
    href: Option<String>,
    data_format: Option<DataFormat>,
    content: ArcLock<Vec<ArcLock<Question>>>,
}

/// # Fields
///
/// ---
impl Record {
    /// Corresponds to the `ident` attribute of a `<record>` element.
    ///
    /// Basically it's a single-character from A-Z/ a-z for id.
    pub fn ident(&self) -> &char {
        &self.id
    }

    /// a read-write view of the `ident` field.e
    pub fn ident_mut(&mut self) -> &mut char {
        &mut self.id
    }

    /// Corresponds with the `skip` attribute of a `<record>` elememnt
    ///
    /// From the official documentation:
    ///
    /// (Optional) 'skip' attribute can be used to ignore one or more initial
    /// records in the Data File. This will be most useful for csv Data
    /// Files where the first line is often used as documentation (e.g.
    /// names for the columns/fields) for the succeeding values.
    pub fn skip(&self) -> &Option<String> {
        &self.skip
    }

    /// a read-write borrow of the `skip` field
    pub fn skip_mut(&mut self) -> &mut Option<String> {
        &mut self.skip
    }

    /// (Optional) path to the data file the current datamap ties to.
    /// This corresponds to the `href` attribute of a `<record>` element
    ///
    /// Note that using an href attribute ties the specification to the Data
    /// File and may cause problems if the Metadata File and Data File are
    /// moved.
    pub fn href(&self) -> Option<&str> {
        self.href.as_deref()
    }

    /// returns a read-write borrow of the `href` field
    pub fn href_mut(&mut self) -> Option<&mut str> {
        self.href.as_deref_mut()
    }

    pub(crate) fn _set_href(&mut self, href: Option<String>) {
        self.href = href;
    }

    /// Indicating types of the data the current datamap file binds to
    /// This corresponds to the `format` attribute of a `<record>` element.
    ///
    /// Introduced in triple-s 2.0
    pub fn data_format(&self) -> Option<&DataFormat> {
        self.data_format.as_ref()
    }

    /// A read-write borrow of the current `data_format` field
    pub fn data_format_mut(&mut self) -> &mut Option<DataFormat> {
        &mut self.data_format
    }

    /// Collections of [`Question`] instances of a survey, this corresponds to the
    /// lists of `<variable>` child nodes
    pub fn content(&self) -> RwLockReadGuard<'_, Vec<ArcLock<Question>>> {
        self.content.read()
    }

    /// A read-write borrow of contents in a survey
    pub fn content_mut(&mut self) -> RwLockWriteGuard<'_, Vec<ArcLock<Question>>> {
        self.content.write()
    }

    /// List of all questions in the current datamap instance
    #[inline]
    pub fn question_names(&self) -> Vec<String> {
        self.content()
            .iter()
            .map(|question| question.read().name())
            .collect::<Vec<String>>()
    }
}

impl Record {
    /// Create an empty [`Record`] instance with default settings for putting data in.
    ///
    /// Field values:
    ///
    /// ident: `'A'`
    /// skip: `None`
    /// href: `None`
    /// data_format: `None`
    /// content: Vec::new()
    ///
    /// ```rust
    /// use triple_s::Record;
    ///
    /// let record = Record::empty();
    ///
    /// // Field values
    /// assert_eq!(record.ident(), &'A');
    /// assert!(record.skip().is_none());
    /// assert!(record.href().is_none());
    /// assert!(record.data_format().is_none());
    /// assert_eq!(record.content().len(), 0);
    ///
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn empty() -> Self {
        Self {
            id: 'A',
            skip: None,
            href: None,
            data_format: None,
            content: lock_it_up(Vec::new()),
        }
    }

    /// Check if current [`Record`] contains any [`Questions`]
    ///
    /// # Example
    ///
    /// ```rust
    /// use triple_s::{QuestionOptions, Record};
    ///
    /// let mut record = Record::empty();
    /// assert_eq!(record.is_empty(), true);
    ///
    /// let question = QuestionOptions::new("Q1").finish()?;
    /// record.add_question(question);
    /// assert_eq!(record.is_empty(), false);
    ///
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn is_empty(&self) -> bool {
        self.content().is_empty()
    }

    /// Count total number of questions in the current record.
    ///
    /// # Example
    ///
    /// ```rust
    /// use triple_s::{QuestionOptions, Record};
    ///
    /// let mut record = Record::empty();
    /// assert_eq!(record.len(), 0);
    ///
    /// let question = QuestionOptions::new("Q1").finish()?;
    /// record.add_question(question);
    /// assert_eq!(record.len(), 1);
    ///
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn len(&self) -> usize {
        self.content().len()
    }

    /// Get a question from it's name
    ///
    /// Used internally
    #[inline]
    fn find_question(&self, question_name: &str) -> Option<ArcLock<Question>> {
        self.content
            .read()
            .iter()
            .find(|item| item.read().name().to_uppercase() == question_name.to_uppercase())
            .cloned()
    }

    /// get a question by its question name, name matching is case insensitive.
    pub fn get(&self, question_name: &str) -> Option<ArcRwLockReadGuard<RawRwLock, Question>> {
        self.find_question(question_name)
            .map(|item| item.read_arc())
    }

    /// Remove a question from current record, returns the removed question.
    ///
    /// Name matching is case insensitive.
    pub fn remove_question(&mut self, question_name: &str) -> Option<ArcLock<Question>> {
        let upper_case = question_name.to_uppercase();
        let index_maybe = self
            .content_mut()
            .iter()
            .position(|item| item.read().name().to_uppercase() == upper_case);

        index_maybe.map(|index| self.content_mut().remove(index))
    }

    /// Add a question to the current [`Record`] instance
    ///
    /// Would overwrite existing item if question with the same name already exists.
    /// Name matching is case insensitive.
    ///
    /// # Example
    /// ```rust
    /// # use triple_s::{Record, QuestionOptions};
    ///
    /// let question = QuestionOptions::new("Q1").finish()?;
    /// let mut record = Record::empty();
    /// record.add_question(question);
    ///
    /// assert_eq!(record.len(), 1);
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn add_question(&mut self, question: Question) {
        let query = question.name().to_uppercase();
        let mut content = self.content_mut();
        match content
            .iter_mut()
            .find(|item| item.read().name().to_uppercase() == query)
        {
            Some(previous) => {
                log::warn!(
                    "A question named `{}` already exists. The existing question will be \
                     replaced with the new one.",
                    question.name()
                );

                *previous = lock_it_up(question);
            }
            None => {
                content.push(lock_it_up(question));
            }
        }
    }

    /// Add multiple questions to the current [`Record`]
    ///
    /// # Example
    /// ```rust
    /// # use triple_s::{Record, QuestionOptions};
    /// 
    /// let questions = [
    ///     QuestionOptions::new("Q1").finish()?,
    ///     QuestionOptions::new("Q2").finish()?,
    ///     QuestionOptions::new("Q3").finish()?,
    /// ];
    ///
    /// let mut record = Record::empty();
    /// record.add_questions(questions.into_iter());
    ///
    /// assert_eq!(record.len(), 3);
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn add_questions(&mut self, questions: impl IntoIterator<Item = Question>) {
        questions
            .into_iter()
            .for_each(|item| self.add_question(item))
    }

    /// <div class="warning">
    ///
    /// This method is skipped by feature `datamap-only`.
    ///
    /// </div>
    ///
    /// Create polars schema based on the `question_type` of each questions
    /// in the current collection.
    #[cfg(not(feature = "datamap-only"))]
    pub fn schema(&self) -> Schema {
        let iterator = self
            .content()
            .clone()
            .into_iter()
            .filter_map(|question| {
                let question = question.read();
                if question.is_none_type() {
                    None
                } else {
                    Some((question.name().into(), question.polars_dtype()))
                }
            })
            .into_iter();
        Schema::from_iter(iterator)
    }

    /// export to triple-s classic.
    pub fn to_classic(&self) -> Result<String> {
        let mut output = format!("RECORD {}\n", self.id);
        for question in self.content.read().iter() {
            output.push_str(&question.read().to_classic()?);
        }
        output.push_str("END RECORD\n");
        Ok(output)
    }

    /// Serialises the record and its questions as a Triple-S XML `<record>`
    /// element.
    pub fn to_xml(&self) -> Result<String> {
        let mut writer = Writer::new_with_indent(Vec::new(), ' ', 2);
        self.write_xml(&mut writer)?;
        String::from_utf8(writer.into_inner()).map_err(anyhow::Error::from)
    }

    /// Writes the record to the supplied writer, propagating question and I/O
    /// errors.
    pub fn write_xml<W: std::io::Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        if self.id == '\0' {
            return Err(InvalidArg::new("Record ident must be set before XML export").into());
        }
        let ident = self.id.to_string();
        let mut element = writer
            .create_element("record")
            .with_attribute(("ident", ident.as_str()));
        for (name, value) in [("skip", &self.skip), ("href", &self.href)] {
            if let Some(value) = value {
                element = element.with_attribute((name, value.as_str()));
            }
        }
        if let Some(value) = &self.data_format {
            element = element.with_attribute(("format", value.to_string().as_str()));
        }
        element.write_inner_content(|children| {
            for question in self.content.read().iter() {
                let question = question.read();
                question
                    .write_xml(children)
                    .with_context(|| format!("When exporting question '{}'", question.name()))
                    .map_err(std::io::Error::other)?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// Read data file
///
/// ---
impl Record {
    #[cfg(not(feature = "datamap-only"))]
    pub(crate) fn scan_data_file(
        &self,
        path_data: &Path,
        data_format: &DataFormat,
        show_pbar: bool,
    ) -> Result<Box<dyn Iterator<Item = Result<Row<'static>>> + '_>> {
        let file = File::open(path_data)
            .map_err(error::FileReadError::from)
            .with_context(|| format!("When opening '{}'", path_data.display()))?;
        let reader = TextReader::new(BufReader::new(file));
        let mut reader = BufReader::new(reader);

        // first apply skip...
        let skip = self
            .skip
            .as_deref()
            .unwrap_or("0")
            .parse::<usize>()
            .context("Record skip must be a non-negative integer")?;
        let mut discarded = Vec::new();
        for _ in 0..skip {
            discarded.clear();
            if reader.read_until(b'\n', &mut discarded)? == 0 {
                break;
            }
        }

        let progress = if show_pbar {
            Some(
                ProgressBar::new_spinner()
                    .with_style(
                        ProgressStyle::with_template(
                            "{spinner:.cyan} Reading: {pos} responses",
                        )
                        .unwrap(),
                    )
                    .with_finish(indicatif::ProgressFinish::WithMessage("Done".into())),
            )
        } else {
            None
        };

        match data_format {
            DataFormat::Fixed => self.scan_fixed_width(reader, progress),
            DataFormat::Csv => self.scan_csv(reader, progress),
        }
    }

    #[cfg(not(feature = "datamap-only"))]
    #[inline(always)]
    fn parsing_plan(&self) -> Result<Vec<ResponseParser>> {
        self.content
            .read()
            .iter()
            .map(|question| ResponseParser::from_question_read_guard(question.read()))
            .collect()
    }

    #[cfg(not(feature = "datamap-only"))]
    fn scan_fixed_width(
        &self,
        mut reader: BufReader<TextReader<BufReader<File>>>,
        progress: Option<ProgressBar>,
    ) -> Result<Box<dyn Iterator<Item = Result<Row<'static>>>>> {
        let parsers = self.parsing_plan()?;
        let width = parsers
            .iter()
            .map(|p| p.end)
            .max()
            .context("Cannot determine record width: no questions")?;
        anyhow::ensure!(width > 0, "Record width must be positive");

        let mut finished = false;
        let records = std::iter::from_fn(move || {
            if finished {
                return None;
            }
            match Self::read_one_record(&mut reader, width) {
                Ok(row) if row.is_empty() => {
                    finished = true;
                    None
                }
                Ok(row) => Some(Ok(row)),
                Err(error) => {
                    finished = true;
                    Some(Err(error))
                }
            }
        });

        let iterator = crate::datamap::parsing::parallel_rows(records, move |row| {
            crate::datamap::parsing::parse_fixed(&parsers, &row?)
        });

        if let Some(pbar) = progress {
            Ok(Box::new(iterator.progress_with(pbar)))
        } else {
            Ok(Box::new(iterator))
        }
    }

    #[cfg(not(feature = "datamap-only"))]
    fn scan_csv(
        &self,
        reader: BufReader<TextReader<BufReader<File>>>,
        progress: Option<ProgressBar>,
    ) -> Result<Box<dyn Iterator<Item = Result<Row<'static>>>>> {
        let parsers = self.parsing_plan()?;
        let records = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(reader)
            .into_records()
            .enumerate();

        let iterator = crate::datamap::parsing::parallel_rows(records, move |(index, row)| {
            let row = row.with_context(|| format!("When reading CSV record {}", index + 1))?;
            crate::datamap::parsing::parse_csv(&parsers, &row)
        });

        if let Some(pbar) = progress {
            Ok(Box::new(iterator.progress_with(pbar)))
        } else {
            Ok(Box::new(iterator))
        }
    }

    /// <div class="warning">
    ///
    /// This method is skipped by feature `datamap-only`.
    ///
    /// </div>
    ///
    /// Validate an `.asc` or `.csv` file against the record's questions and skip setting.
    /// Invalid Unicode sequences become `�` (U+FFFD).
    ///
    /// This method simply validates data file and would not alter any existing fields.
    #[cfg(not(feature = "datamap-only"))]
    pub fn validate_data(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let data_format = DataFormat::from_path(path)?;
        let file = File::open(path)
            .map_err(error::FileReadError::from)
            .with_context(|| format!("When opening '{}'", path.display()))?;
        let skip = self
            .skip
            .as_deref()
            .unwrap_or("0")
            .parse::<usize>()
            .context("Record skip must be a non-negative integer")?;
        let file = TextReader::new(BufReader::new(file));
        let content = self.content();

        match data_format {
            DataFormat::Csv => {
                let mut reader = csv::ReaderBuilder::new()
                    .has_headers(false)
                    .flexible(true)
                    .from_reader(file);

                for (index, row) in reader.records().enumerate().skip(skip) {
                    let row =
                        row.with_context(|| format!("When reading CSV record {}", index + 1))?;

                    content
                        .par_iter()
                        .map(|item| item.read().validate_csv_entry(&row))
                        .collect::<Vec<_>>()
                        .into_iter()
                        .collect::<Result<()>>()
                        .with_context(|| {
                            format!("When trying to extract data from line {}", index)
                        })?;
                }
                Ok(())
            }
            DataFormat::Fixed => {
                let lines = BufReader::new(file).lines(); // each line is treated as data from one respondent

                for (index, line) in lines.enumerate().skip(skip) {
                    let line = line?;
                    content
                        .par_iter()
                        .map(|item| item.read().validate_asc_entry(&line))
                        .collect::<Vec<_>>()
                        .into_iter()
                        .collect::<Result<()>>()
                        .with_context(|| {
                            format!("When trying to extract data from line {}", index)
                        })?;
                }

                Ok(())
            }
        }
    }

    /// extract one row of data from a fixed width data read
    #[cfg(not(feature = "datamap-only"))]
    fn read_one_record<R: BufRead>(reader: &mut R, record_width: usize) -> Result<String> {
        anyhow::ensure!(record_width > 0, "Record width must be positive");

        let mut output = Vec::with_capacity(record_width);
        let mut characters = 0;

        loop {
            let (consumed, record_complete) = {
                let buffer = reader.fill_buf()?;
                if buffer.is_empty() {
                    break; // EOF, possibly a shorter final record
                }

                let ascii_len = (record_width - characters).min(buffer.len());
                if ascii_len > 0 && buffer[..ascii_len].is_ascii() {
                    output.extend_from_slice(&buffer[..ascii_len]);
                    characters += ascii_len;
                    reader.consume(ascii_len);
                    if characters == record_width {
                        break;
                    }
                    continue;
                }

                let mut end = 0;
                while end < buffer.len() {
                    let byte = buffer[end];
                    // UTF-8 continuation bytes have the bit pattern 10xxxxxx.
                    let starts_character = (byte & 0b1100_0000) != 0b1000_0000;
                    if starts_character {
                        if characters == record_width {
                            break;
                        }
                        characters += 1;
                    }
                    end += 1;
                }

                // Include continuation bytes belonging to the last character, even when that character crosses a buffer boundary.
                output.extend_from_slice(&buffer[..end]);
                (end, end < buffer.len())
            };

            reader.consume(consumed);
            if record_complete {
                break;
            }
        }

        // Validate the assembled record once.
        let record =
            String::from_utf8(output).context("Invalid UTF-8 in fixed-width record")?;

        // Consume optional separators without trimming meaningful spaces.
        if reader.fill_buf()?.first() == Some(&b'\r') {
            reader.consume(1);
        }
        if reader.fill_buf()?.first() == Some(&b'\n') {
            reader.consume(1);
        }

        Ok(record)
    }
}

#[cfg(feature = "pyo3")]
#[pymethods]
impl Record {
    /// Create a Record instance.
    ///
    /// Returns:
    ///     str: The Triple-S XML representation.
    #[pyo3(name = "to_xml")]
    fn py_to_xml(&self) -> PyResult<String> {
        self.to_xml().map_err(py_value_error)
    }

    /// Corresponds to the `ident` attribute of a `<record>` element.
    ///
    /// Basically it's a single-character from A-Z/ a-z for id.
    #[getter(ident)]
    fn py_get_ident(&self) -> PyResult<char> {
        Ok(self.id.clone())
    }

    /// Set the id.
    #[setter(ident)]
    fn py_set_ident(&mut self, value: char) -> PyResult<()> {
        self.id = value;
        Ok(())
    }

    /// Indicating types of the data the current datamap file binds to
    /// This corresponds to the `format` attribute of a `<record>` element.
    ///
    /// Introduced in triple-s 2.0
    #[getter(data_format)]
    fn py_get_data_format(&self) -> PyResult<Option<DataFormat>> {
        Ok(self.data_format.clone())
    }

    #[setter(data_format)]
    fn py_set_data_format<'py>(
        &mut self,
        data_format: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        self.data_format = match data_format {
            None => None,
            Some(bound) => {
                let value = if let Ok(value) = bound.extract::<DataFormat>() {
                    value
                } else if let Ok(value) = bound.extract::<&str>() {
                    value
                        .parse::<DataFormat>()
                        .with_context(|| {
                            format!(
                                "Expect to triple_s.DataFormat instance or one of {:?}, got: \
                                 '{}'.",
                                DataFormat::available_options(),
                                value
                            )
                        })
                        .map_err(|err| exceptions::PyValueError::new_err(format!("{err:#}")))?
                } else {
                    let type_name = get_type_name(bound)?;
                    return Err(exceptions::PyTypeError::new_err(format!(
                        "Expect to triple_s.DataFormat instance or one of {:?}, got: '{}'.",
                        DataFormat::available_options(),
                        type_name
                    )));
                };
                Some(value)
            }
        };

        Ok(())
    }

    /// (Optional) path to the data file the current datamap ties to.
    ///
    /// This corresponds to the href attribute of a <record> element.
    /// Setting it edits metadata only; use `read_data(datamap, path, show_progress)` to load respondent data.
    #[getter(href)]
    fn py_get_href(&self) -> PyResult<Option<&str>> {
        Ok(self.href())
    }

    #[setter(href)]
    fn py_set_href(&mut self, href: Option<String>) -> PyResult<()> {
        self.href = href;
        Ok(())
    }

    /// (Optional) corresponds to the 'skip' attribute of the `<record>` xml element.
    ///
    /// Used to ignore one or more initial records in the Data File.
    /// This will be most useful for csv Data Files where the first line is often used as
    /// documentation (e.g. names for the columns/fields) for the succeeding values.
    #[getter(skip)]
    fn py_get_skip(&self) -> PyResult<Option<String>> {
        Ok(self.skip.clone())
    }

    #[setter(skip)]
    fn py_set_skip(&mut self, skip: Option<String>) -> PyResult<()> {
        self.skip = skip;
        Ok(())
    }

    /// Collections of [`Question`] instances of a survey, this corresponds to the
    /// lists of `<variable>` child nodes
    #[getter(content)]
    fn py_get_content<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items = self
            .content
            .read()
            .clone()
            .into_iter()
            .map(|item| item.read().clone());
        PyTuple::new(py, items)
    }

    /// Get a question by name, returning `None` if it doesn't exist.
    ///
    /// Name matching is not case sensitive.
    ///
    /// Args:
    ///     question_name (str): Name of the question; matching is case insensitive.
    ///
    /// Returns:
    ///     Question | None: The matching question, or None if it does not exist.
    #[pyo3(name="get", signature=(question_name:"str"))]
    pub fn py_get(&self, question_name: &str) -> Option<Question> {
        self.find_question(question_name)
            .map(|item| item.read().clone())
    }

    /// List of question names in the record
    #[getter(question_names)]
    fn py_get_question_names(&self) -> Vec<String> {
        self.question_names()
    }

    /// Total num of questions in the record. Also used by `len()`
    #[getter(num_questions)]
    fn py_get_num_questions(&self) -> usize {
        self.content().len()
    }

    /// Check if current [`Record`] contains any [`Questions`]
    #[pyo3(name = "is_empty")]
    fn py_is_empty(&self) -> bool {
        self.is_empty()
    }

    fn __len__(&self) -> usize {
        self.py_get_num_questions()
    }

    pub(crate) fn __getitem__<'py>(&self, index: &Bound<'py, PyAny>) -> PyResult<Py<PyAny>> {
        let py = index.py();

        if let Ok(number) = index.extract::<isize>() {
            let total_length = self.__len__();
            let sanitised = normalize_py_index(number, total_length)
                .ok_or(exceptions::PyIndexError::new_err(number))?;
            let item = self
                .content
                .read()
                .get(sanitised)
                .map(|item| item.read().clone())
                .ok_or(exceptions::PyIndexError::new_err(number))?;
            item.into_py_any(py)
        } else if let Ok(question_name) = index.extract::<String>() {
            self.py_get(&question_name)
                .ok_or(exceptions::PyKeyError::new_err(format!(
                    "Unable to find question with name '{}'",
                    question_name
                )))?
                .into_py_any(py)
        } else if let Ok(indicies) = index.cast::<PySlice>() {
            let total = self.__len__() as isize;
            let content_read = self.content.read();
            let indicies = extract_indicies(indicies, total)?;
            let result = indicies
                .into_iter()
                .map(|idx| {
                    let result = content_read
                        .get(idx as usize)
                        .ok_or(exceptions::PyIndexError::new_err(idx))?
                        .read()
                        .clone();
                    Ok(result)
                })
                .collect::<PyResult<Vec<Question>>>()?;
            result.into_py_any(py)
        } else {
            let type_name = index.get_type().name()?.extract::<String>()?;
            Err(exceptions::PyTypeError::new_err(format!(
                "`index` must be question index (as `int`) or question name (as `str`), \
                 found: {}",
                type_name
            )))
        }
    }

    pub(crate) fn __iter__(&self, py: Python<'_>) -> PyResult<Py<RecordIterator>> {
        let content = self.content().clone();
        Py::new(py, RecordIterator { content, index: 0 })
    }

    /// Add a question to the current [`Record`] instance
    ///
    /// Would overwrite existing item if question with the same name already exists.
    ///
    /// Args:
    ///     question (Question): Question to append to the record.
    ///
    /// Returns:
    ///     None: This method updates or validates the existing object in place.
    #[pyo3(name = "add_question")]
    fn py_add_question(&mut self, question: Question) -> PyResult<()> {
        let deepcopy = question.deepcopy();
        self.add_question(deepcopy);
        Ok(())
    }

    /// Add multiple questions to the current [`Record`] instance
    ///
    /// Would overwrite existing item if question with the same name already exists.
    ///
    /// Args:
    ///     question (Question): Question to append to the record.
    #[pyo3(name = "add_questions")]
    fn py_add_questions(&mut self, questions: Vec<Question>) -> PyResult<()> {
        let questions = questions.into_iter().map(|item| item.deepcopy());
        self.add_questions(questions);
        Ok(())
    }

    /// Remove a question from current record, returns the removed question.
    ///
    /// Name matching is case insensitive.
    ///
    /// Args:
    ///     question_name (str): Name of the question; matching is case insensitive.
    ///
    /// Returns:
    ///     Question | None: An independent copy of the removed question, or None if it was not found.
    #[pyo3(name = "remove_question")]
    fn py_remove_question(&mut self, question_name: &str) -> PyResult<Option<Question>> {
        let deepcopy = self
            .remove_question(question_name)
            .map(|item| item.read().deepcopy());
        Ok(deepcopy)
    }

    /// Create new instance from dictionary with the following keys:
    ///
    /// 'ident' (str|None, *optional*):
    ///     id of the [`Record`] instance, default 'A'.
    ///
    /// 'href' (str|None, *optional*):
    ///     href,
    ///     Default to be 'None'
    ///
    /// 'data_format' (str|DataFormat|None, *optional*):
    ///     data source, default 'None'
    ///
    /// 'content' (List[Question|dict], *optional*):
    ///     list of [`Question`] instance or dictionaries to pass to
    ///     Question.from_dict,
    ///     Default to be an empty list (`[]`)
    ///
    /// Args:
    ///     content (dict): Fields used to construct the Record instance, as described above.
    ///
    /// Returns:
    ///     Record: The constructed Record instance.
    #[pyo3(name = "from_dict")]
    #[staticmethod]
    #[allow(unused_variables)]
    pub(crate) fn py_from_dict(content: Bound<'_, PyDict>) -> PyResult<Self> {
        let ident = content
            .get_item("ident")?
            .map(|item| item.extract::<Option<char>>())
            .transpose()?
            .flatten()
            .unwrap_or('A');

        let href = content
            .get_item("href")?
            .map(|item| item.extract::<Option<String>>())
            .transpose()?
            .flatten();

        let skip = content
            .get_item("skip")?
            .map(|item| item.extract::<Option<String>>())
            .transpose()?
            .flatten();

        let questions = content
            .get_item("content")?
            .map(|item| item.extract::<Vec<Bound<'_, PyAny>>>())
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .map(|item| {
                let question = Question::from_py_any(item)?;
                Ok(lock_it_up(question))
            })
            .collect::<PyResult<Vec<ArcLock<Question>>>>()?;

        let data_format = content
            .get_item("data_format")?
            .map(|item| {
                if let Ok(item) = item.extract::<Option<String>>() {
                    item.map(|val| {
                        DataFormat::from_str(&val)
                            .with_context(|| {
                                format!(
                                    "Expect to be one of: {:?}",
                                    DataFormat::available_options()
                                )
                            })
                            .map_err(|err| {
                                exceptions::PyValueError::new_err(format!("{:?}", err))
                            })
                    })
                    .transpose()
                } else if let Ok(val) = item.extract::<DataFormat>() {
                    Ok(Some(val))
                } else {
                    let type_name = get_type_name(&item)?;
                    Err(exceptions::PyTypeError::new_err(format!(
                        "Expect value of 'data_format' key to be one of {:?}, NoneType or \
                         `DataFormat` instance, got '{}'",
                        DataFormat::available_options(),
                        type_name
                    )))
                }
            })
            .transpose()?
            .flatten();

        Ok(Self {
            id: ident,
            href: href,
            skip: skip,
            data_format: data_format,
            content: lock_it_up(questions),
        })
    }

    /// Creates a new empty [`Record`] instance.
    ///
    /// Returns:
    ///     Record: The constructed Record instance.
    ///
    /// Examples:
    ///
    ///     .. code-block:: python
    ///
    ///
    ///         from triple_s import Record
    ///
    ///         record = Record.empty()
    ///         assert len(record) == 0
    #[staticmethod]
    #[pyo3(name = "empty")]
    fn py_empty() -> Self {
        Self::empty()
    }

    /// Validate an `.asc` or `.csv` file without changing metadata or loading data.
    /// Invalid Unicode sequences become `�` (U+FFFD).
    /// Use `read_data(datamap, path, show_progress)` to load respondent data.
    ///
    /// Args:
    ///     path (str): Path to an .asc or .csv respondent data file.
    ///
    /// Returns:
    ///     None: None if validation succeeds.
    #[pyo3(name = "validate_data")]
    fn py_validate_data(&self, path: &str) -> PyResult<()> {
        self.validate_data(path).map_err(py_value_error)
    }
}

// ---------- Helpers -----------
#[cfg(feature = "pyo3")]
#[pyclass]
pub(crate) struct RecordIterator {
    content: Vec<ArcLock<Question>>,
    index: usize,
}

#[cfg(feature = "pyo3")]
#[pymethods]
impl RecordIterator {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__<'py>(&mut self) -> PyResult<Option<Question>> {
        let question = self.content.get(self.index).map(|item| item.read().clone());
        self.index += 1;
        Ok(question)
    }
}

#[cfg(not(feature = "datamap-only"))]
#[cfg(test)]
mod tests {
    #[cfg(not(feature = "datamap-only"))]
    use super::*;

    #[cfg(not(feature = "datamap-only"))]
    #[test]
    fn test_unicode_fixed_records_across_buffers() {
        for capacity in 1..=12 {
            for separator in ["", "\n", "\r\n"] {
                let input = ["A中😀 ", "é BC"].join(separator);
                let mut reader = BufReader::with_capacity(capacity, input.as_bytes());
                assert_eq!(Record::read_one_record(&mut reader, 4).unwrap(), "A中😀 ");
                assert_eq!(Record::read_one_record(&mut reader, 4).unwrap(), "é BC");
                assert_eq!(Record::read_one_record(&mut reader, 4).unwrap(), "");
            }
        }
    }

    #[cfg(not(feature = "datamap-only"))]
    #[test]
    fn test_fixed_width_record_separators_preserve_fields() {
        for separator in ["\n", "\r\n", ""] {
            for trailing_separator in [false, true] {
                let mut input = ["a   ", "  b ", "    "].join(separator);
                if trailing_separator {
                    input.push_str(separator);
                }
                // A tiny buffer also exercises CRLF across buffer boundaries.
                let mut reader = BufReader::with_capacity(1, input.as_bytes());
                for expected in ["a   ", "  b ", "    ", ""] {
                    assert_eq!(Record::read_one_record(&mut reader, 4).unwrap(), expected);
                }
            }
        }
    }
}
