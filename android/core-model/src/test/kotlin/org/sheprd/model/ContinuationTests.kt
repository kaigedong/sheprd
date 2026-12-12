package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ContinuationTests {
    @Test fun onlyCompletedResponsesHaveActions() {
        val entries = SheprdJson.decodeFromString<List<Entry>>(
            """[
                {"id":1,"kind":{"type":"agent","text":"One"}},
                {"id":2,"kind":{"type":"user","text":"A steer"}},
                {"id":3,"kind":{"type":"turn","duration_ms":5,"end":"done","ended_ms":12}},
                {"id":4,"kind":{"type":"agent","text":"Partial"}},
                {"id":5,"kind":{"type":"turn","duration_ms":1,"end":"failed","ended_ms":14}},
                {"id":6,"kind":{"type":"agent","text":"Live"}}
            ]""",
        )
        val point = ResponsePoint(3, 12)
        assertEquals(mapOf(1L to point, 3L to point), ResponsePoint.points(entries))
    }
}
