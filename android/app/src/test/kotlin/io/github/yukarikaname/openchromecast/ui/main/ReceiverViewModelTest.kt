package io.github.yukarikaname.openchromecast.ui.main

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReceiverViewModelTest {
  @Test
  fun a_receiver_starts_off_and_a_cast_belongs_to_a_running_one() {
    val viewModel = ReceiverViewModel()
    assertTrue(!viewModel.state.running)

    viewModel.setRunning(true)
    viewModel.setCast(CastInfo("A movie"))
    assertEquals("A movie", viewModel.state.cast?.title)

    viewModel.setRunning(false)
    assertNull(viewModel.state.cast)
  }

  @Test
  fun starting_with_os_is_an_independent_choice() {
    val viewModel = ReceiverViewModel()
    assertTrue(!viewModel.state.startWithOs)

    viewModel.setStartWithOs(true)
    assertTrue(viewModel.state.startWithOs)
    assertTrue(!viewModel.state.running)
  }
}
