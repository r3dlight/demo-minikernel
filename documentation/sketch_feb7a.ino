#include <ESP32DMASPISlave.h>

ESP32DMASPI::Slave spi;

static constexpr size_t BUFFER_SIZE = 256;
static constexpr size_t QUEUE_SIZE = 1;
uint8_t *dma_tx_buf;
uint8_t *dma_rx_buf;

void setup() {
  int i;
  Serial.begin(115200);
  delay(2000);
  Serial.println("setup");
  // to use DMA buffer, use these methods to allocate buffer
  dma_tx_buf = spi.allocDMABuffer(BUFFER_SIZE);
  dma_rx_buf = spi.allocDMABuffer(BUFFER_SIZE);
  for (i = 0; i < BUFFER_SIZE; i++) dma_tx_buf[i] = i;

  spi.setDataMode(SPI_MODE0);           // default: SPI_MODE0
  spi.setMaxTransferSize(BUFFER_SIZE);  // default: 4092 bytes
  spi.setQueueSize(QUEUE_SIZE);         // default: 1

  // begin() after setting
  spi.begin();  // default: HSPI (please refer README for pin assignments)
  delay(2000);
  Serial.println("setup done");
}

int n = 0, fail = 0;

void loop() {
    if (spi.hasTransactionsCompletedAndAllResultsHandled()) {
        spi.queue(dma_tx_buf, dma_rx_buf, BUFFER_SIZE);
        spi.trigger();
    }

    // you can do some other stuff here
    // NOTE: you can't touch dma_tx/rx_buf because it's in-flight in the background

    // if all transactions are completed and all results are ready, handle results
    if (spi.hasTransactionsCompletedAndAllResultsReady(QUEUE_SIZE)) {
        // get received bytes for all transactions
        size_t received_bytes = spi.numBytesReceived();
        if (received_bytes) {
        for (int i = 0; i < BUFFER_SIZE; i++) {
      if (dma_rx_buf[i] != (uint8_t)(i & 0xFF)) {
        fail++;
        Serial.printf("%d-%d-%d-%02x-%d\r\n", n++, fail, received_bytes, dma_rx_buf[i], i);
        break;
      }
    }
  }
    }
  //delay(1);
}
