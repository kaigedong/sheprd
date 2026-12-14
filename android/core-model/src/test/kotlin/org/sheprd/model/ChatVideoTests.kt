package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatVideoTests {
    @Test
    fun filesAndSignedWebVideos() {
        assertTrue(VideoSource.isFile("folder/screen capture.M4V"))
        assertFalse(VideoSource.isFile("folder.mp4/notes.txt"))
        assertTrue(VideoSource.isStream("https://example.org/clip.MP4?token=value#t=4"))
        assertTrue(VideoSource.isStream("https://example.org/live.m3u8"))
        for (url in listOf("file:///a.mov", "https://user@host/a.mp4", "https://host/watch?file=a.mp4", "https://host/video")) {
            assertFalse(VideoSource.isStream(url))
        }
    }

    @Test
    fun desktopCardInExistingReply() {
        val blocks = MarkdownBlock.parse("[Sheprd-Wiggle.mp4](</Users/me/Movies/Sheprd-Wiggle.mp4>)\n\nA silent loop.")
        assertEquals("Sheprd-Wiggle.mp4", blocks.mapNotNull(ChatVideo::from).single().name)
        assertEquals("movie.MOV", ChatVideo.from(MarkdownBlock.Paragraph("[watch](/tmp/movie.MOV)"))?.name)
        for (text in listOf(
            "[web](https://example.org/a.mp4)", "[share](//host/a.mov)", "[doc](/a.pdf)",
            "[a](/a.mp4) and [b](/b.mp4)", "![image](/a.mp4)", "~~~\n[a](/a.mp4)\n~~~",
        )) assertTrue(MarkdownBlock.parse(text).mapNotNull(ChatVideo::from).isEmpty())
    }

    @Test
    fun lookupIdentifiesTheChatAndReply() {
        val video = requireNotNull(ChatVideo.from(MarkdownBlock.Paragraph("[demo](</tmp/a clip.mp4>)")))
        val epoch = "07e1c5d1-fbf4-5408-a41e-c08ed978d184"
        val json = SheprdJson.encodeToString(ChatVideoRequest.serializer(), video.request("core:a", epoch, 139))
        assertEquals(
            SheprdJson.parseToJsonElement("""{"pane":"core:a","epoch":"$epoch","entry":139,"path":"/tmp/a clip.mp4"}"""),
            SheprdJson.parseToJsonElement(json),
        )
    }
}
