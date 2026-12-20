import io
import os
import unittest
import urllib.error
from unittest import mock

import discord

NOTES = "Changes in Vale 0.3.0:\n\n- Add the frame break (#906)\n- Remove Isotherm (#909)\n"
RELEASE = "https://github.com/zachhannum/vale/releases/tag/v0.3.0"


class Message(unittest.TestCase):
    def test_desktop_links_each_file_of_the_release(self):
        embed = discord.message("desktop", "0.3.0", NOTES, RELEASE)["embeds"][0]
        self.assertEqual(embed["title"], "Vale 0.3.0 for macOS, Windows, and Linux")
        self.assertEqual(embed["url"], RELEASE)
        download = "https://github.com/zachhannum/vale/releases/download/v0.3.0"
        for name, file in discord.DESKTOP_FILES:
            self.assertIn(f"[{name}]({download}/{file})", embed["description"])

    def test_ios_gives_the_public_link(self):
        link = "https://testflight.apple.com/join/abc"
        embed = discord.message("ios", "0.3.0", NOTES, link)["embeds"][0]
        self.assertEqual(embed["title"], "Vale 0.3.0 for iPad and iPhone")
        self.assertTrue(embed["description"].endswith(f"Install it with TestFlight: {link}"))

    def test_the_notes_have_no_pr_numbers(self):
        embed = discord.message("ios", "0.3.0", NOTES, "x")["embeds"][0]
        self.assertIn("- Add the frame break\n- Remove Isotherm\n", embed["description"])
        self.assertNotIn("#906", embed["description"])

    def test_the_description_stays_inside_the_limit_and_keeps_the_links(self):
        notes = "Changes:\n\n" + "\n".join(f"- Change number {i} of many" for i in range(400))
        description = discord.message("desktop", "0.3.0", notes, RELEASE)["embeds"][0]["description"]
        self.assertLessEqual(len(description), discord.DESCRIPTION_LIMIT)
        self.assertIn("…", description)
        self.assertIn("Vale-linux.tar.gz", description)

    def test_a_daily_build_warns_and_names_the_commit(self):
        daily = "https://github.com/zachhannum/vale/releases/tag/dailies"
        embed = discord.message("daily-desktop", "abc1234", "- Add a brush", daily)["embeds"][0]
        self.assertEqual(embed["title"], "Daily build of Vale for macOS, Windows, and Linux, commit abc1234")
        self.assertTrue(embed["description"].startswith(discord.WARNING))
        self.assertIn("releases/download/dailies/Vale-macos.dmg", embed["description"])
        ios = discord.message("daily-ios", "abc1234", "", "https://testflight.apple.com/join/x")["embeds"][0]
        self.assertTrue(ios["description"].startswith(discord.WARNING))
        self.assertTrue(ios["description"].endswith("https://testflight.apple.com/join/x"))

    def test_mentions_are_off(self):
        self.assertEqual(discord.message("ios", "0.3.0", "@everyone", "x")["allowed_mentions"], {"parse": []})


class Android(unittest.TestCase):
    def test_the_daily_links_the_apk(self):
        link = "https://github.com/o/vale/releases/download/dailies/Vale-android.apk"
        embed = discord.message("daily-android", "abc1234", "- Add a brush", link)["embeds"][0]
        self.assertEqual(embed["title"], "Daily build of Vale for Android, commit abc1234")
        self.assertIn(f"[Android (Vale-android.apk)]({link})", embed["description"])


class Pins(unittest.TestCase):
    PINS = '{"daily-desktop": "11", "daily-ios": "22", "daily-android": "33"}'

    def test_each_daily_kind_finds_its_pinned_message(self):
        self.assertEqual(discord.pinned("daily-desktop", self.PINS), "11")
        self.assertEqual(discord.pinned("daily-ios", self.PINS), "22")
        self.assertEqual(discord.pinned("daily-android", self.PINS), "33")

    def test_a_release_or_no_pins_has_no_pinned_message(self):
        self.assertIsNone(discord.pinned("ios", self.PINS))
        self.assertIsNone(discord.pinned("daily-ios", ""))
        self.assertIsNone(discord.pinned("daily-ios", '{"daily-ios": "../x"}'))
        with mock.patch("sys.stdout", io.StringIO()):
            self.assertIsNone(discord.pinned("daily-ios", "not json"))

    def test_a_post_changes_the_pinned_message_to_the_same_build(self):
        body = discord.message("daily-ios", "abc1234", "- Add a brush", "https://testflight.apple.com/join/x")
        with (
            mock.patch.dict(os.environ, {"DISCORD_PINS": self.PINS}),
            mock.patch.object(discord, "send") as send,
            mock.patch("sys.stdout", io.StringIO()),
        ):
            discord.edit_pin("https://hook", "daily-ios", body)
        method, url, edit = send.call_args.args
        self.assertEqual((method, url), ("PATCH", "https://hook/messages/22"))
        self.assertEqual(edit["embeds"], body["embeds"])
        self.assertEqual(edit["content"], "")

    def test_a_failed_change_is_only_a_warning(self):
        error = urllib.error.HTTPError("u", 404, "Not Found", {}, io.BytesIO(b"Unknown Message"))
        out = io.StringIO()
        with (
            mock.patch.dict(os.environ, {"DISCORD_PINS": self.PINS}),
            mock.patch.object(discord, "send", side_effect=error),
            mock.patch("sys.stdout", out),
        ):
            discord.edit_pin("https://hook", "daily-desktop", discord.message("daily-desktop", "abc1234", "", "x"), "99")
        self.assertIn("::warning::", out.getvalue())
        self.assertIn("The message 11 of daily-desktop in DISCORD_DAILY_PINS does not exist.", out.getvalue())
        self.assertIn("Pin the new post 99 in #dailies", out.getvalue())


if __name__ == "__main__":
    unittest.main()
