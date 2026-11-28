"""The licence rules of check.py refuse what they are meant to: a
placeholder licence, a statement that quotes nothing, a CC BY source
that does not say how it was changed. And they pass every real record:
:credits_test runs them on those."""

import unittest

from check import licence_problems

GOOD = {
    "name": "A spectrum",
    "provider": "A laboratory",
    "licence": "Creative Commons Attribution 4.0 International",
    "licence_url": "https://creativecommons.org/licenses/by/4.0/",
    "licence_statement": 'Its page: "These data are shared under the Creative Commons - Attribution 4.0 International license."',
    "licence_source": "https://example.org/data, https://example.org/terms",
    "licence_checked": "2026-11-27",
    "url": "https://example.org/data",
    "use": "The sun.",
    "changes": "The build folds it into sixteen wavelengths.",
}


class LicenceRules(unittest.TestCase):
    def test_a_good_record_passes(self):
        self.assertEqual(licence_problems(GOOD), [])

    def test_a_placeholder_fails(self):
        for placeholder in ["None stated", "Unknown", "CC BY-SA?", ""]:
            self.assertTrue(licence_problems({**GOOD, "licence": placeholder}), placeholder)

    def test_the_licence_links_its_own_text(self):
        self.assertTrue(licence_problems({**GOOD, "licence_url": "https://creativecommons.org/licenses/by-sa/4.0/"}))

    def test_cc_by_wants_the_changes(self):
        self.assertTrue(licence_problems({k: v for k, v in GOOD.items() if k != "changes"}))

    def test_the_statement_quotes_the_source(self):
        self.assertTrue(licence_problems({**GOOD, "licence_statement": "Open data, I think."}))

    def test_it_says_where_and_when(self):
        self.assertTrue(licence_problems({**GOOD, "licence_source": "the website"}))
        self.assertTrue(licence_problems({**GOOD, "licence_checked": "last week"}))

    def test_none_stated_is_said_in_the_sources_words(self):
        none = {**GOOD, "licence": "No licence stated", "licence_statement": 'Its page states none: "Source: IUP"'}
        del none["licence_url"]
        self.assertEqual(licence_problems(none), [])


if __name__ == "__main__":
    unittest.main()
