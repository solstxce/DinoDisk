package com.admin.dinodisk

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbManager
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap

object UsbSmartReader {
  const val ACTION_USB_PERMISSION = "com.admin.dinodisk.USB_PERMISSION"
  private val requestedDevices = ConcurrentHashMap<Int, Long>()
  // Remember which NVMe/SAT bridge protocol worked for each plugged-in USB deviceId so refreshes are instant!
  private val cachedProtocol = ConcurrentHashMap<Int, String>()

  private val SMART_NAMES = mapOf(
    1 to "Raw_Read_Error_Rate",
    2 to "Throughput_Performance",
    3 to "Spin_Up_Time",
    4 to "Start_Stop_Count",
    5 to "Reallocated_Sector_Ct",
    7 to "Seek_Error_Rate",
    8 to "Seek_Time_Performance",
    9 to "Power_On_Hours",
    10 to "Spin_Retry_Count",
    12 to "Power_Cycle_Count",
    170 to "Available_Reservd_Space",
    171 to "Program_Fail_Count",
    172 to "Erase_Fail_Count",
    173 to "Wear_Leveling_Count",
    174 to "Unexpect_Power_Loss_Ct",
    177 to "Wear_Range_Delta",
    183 to "Runtime_Bad_Block",
    184 to "End-to-End_Error",
    187 to "Reported_Uncorrect",
    188 to "Command_Timeout",
    189 to "High_Fly_Writes",
    190 to "Airflow_Temperature_Cel",
    191 to "G-Sense_Error_Rate",
    192 to "Power-Off_Retract_Count",
    193 to "Load_Cycle_Count",
    194 to "Temperature_Celsius",
    195 to "Hardware_ECC_Recovered",
    196 to "Reallocated_Event_Count",
    197 to "Current_Pending_Sector",
    198 to "Offline_Uncorrectable",
    199 to "UDMA_CRC_Error_Count",
    200 to "Multi_Zone_Error_Rate",
    230 to "Media_Wearout_Indicator",
    231 to "SSD_Life_Left",
    232 to "Available_Reservd_Space",
    233 to "Media_Wearout_Indicator",
    241 to "Total_LBAs_Written",
    242 to "Total_LBAs_Read",
  )

  private data class BotResult(
    val data: ByteArray,
    val status: Int, // 0 = Command Passed, 1 = Check Condition, 2 = Phase Error
  )

  fun scanUsbDevices(context: Context): JSONArray {
    val result = JSONArray()
    val usbManager = context.getSystemService(Context.USB_SERVICE) as? UsbManager ?: return result

    val devices = try {
      usbManager.deviceList?.values?.toList() ?: emptyList()
    } catch (_: Throwable) {
      emptyList()
    }

    for (device in devices) {
      val msInterface = findMassStorageInterface(device) ?: continue
      val entry = JSONObject()
      entry.put("deviceName", device.deviceName)
      entry.put("vendorId", device.vendorId)
      entry.put("productId", device.productId)
      entry.put("manufacturer", device.manufacturerName ?: "")
      entry.put("product", device.productName ?: "")
      entry.put("isUas", msInterface.interfaceProtocol == 0x62)
      entry.put("usbVersion", if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) device.version else "")

      val hasPerm = try {
        usbManager.hasPermission(device)
      } catch (_: Throwable) {
        false
      }
      entry.put("hasPermission", hasPerm)

      if (!hasPerm) {
        requestPermissionOnce(context, usbManager, device)
        entry.put("error", "Tap Allow on the Android USB permission dialog, then tap Refresh")
        result.put(entry)
        continue
      }

      try {
        entry.put("serial", device.serialNumber ?: "")
      } catch (_: Throwable) {
        entry.put("serial", "")
      }

      probeUsbDrive(usbManager, device, msInterface, entry)
      result.put(entry)
    }

    return result
  }

  private fun requestPermissionOnce(context: Context, usbManager: UsbManager, device: UsbDevice) {
    val now = System.currentTimeMillis()
    val last = requestedDevices[device.deviceId] ?: 0L
    if (now - last < 15_000L) return
    requestedDevices[device.deviceId] = now

    try {
      val intent = Intent(ACTION_USB_PERMISSION).apply {
        setPackage(context.packageName)
      }
      val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
      } else {
        PendingIntent.FLAG_UPDATE_CURRENT
      }
      val pi = PendingIntent.getBroadcast(context, device.deviceId, intent, flags)
      usbManager.requestPermission(device, pi)
    } catch (_: Throwable) {
    }
  }

  private fun findMassStorageInterface(device: UsbDevice): UsbInterface? {
    var fallback: UsbInterface? = null
    for (i in 0 until device.interfaceCount) {
      val iface = device.getInterface(i)
      if (iface.interfaceClass == UsbConstants.USB_CLASS_MASS_STORAGE) {
        if (iface.interfaceProtocol == 0x50) {
          return iface
        }
        if (fallback == null) {
          fallback = iface
        }
      }
    }
    return fallback
  }

  private fun findBulkEndpoints(iface: UsbInterface): Pair<UsbEndpoint, UsbEndpoint>? {
    var epIn: UsbEndpoint? = null
    var epOut: UsbEndpoint? = null
    for (i in 0 until iface.endpointCount) {
      val ep = iface.getEndpoint(i)
      if (ep.type == UsbConstants.USB_ENDPOINT_XFER_BULK) {
        if (ep.direction == UsbConstants.USB_DIR_IN && epIn == null) {
          epIn = ep
        } else if (ep.direction == UsbConstants.USB_DIR_OUT && epOut == null) {
          epOut = ep
        }
      }
    }
    return if (epIn != null && epOut != null) Pair(epIn, epOut) else null
  }

  private fun clearEndpointHalt(conn: UsbDeviceConnection, ep: UsbEndpoint) {
    try {
      conn.controlTransfer(0x02, 0x01, 0, ep.address, null, 0, 500)
    } catch (_: Throwable) {
    }
  }

  private fun botMassStorageReset(
    conn: UsbDeviceConnection,
    iface: UsbInterface,
    epOut: UsbEndpoint,
    epIn: UsbEndpoint
  ) {
    try {
      conn.controlTransfer(0x21, 0xFF, 0, iface.id, null, 0, 500)
    } catch (_: Throwable) {
    }
    clearEndpointHalt(conn, epIn)
    clearEndpointHalt(conn, epOut)
  }

  private fun isKnownNvmeBridge(vid: Int, pid: Int): Boolean {
    return when (vid) {
      0x0BDA -> pid in listOf(0x9210, 0x9211, 0x9220, 0x9201) // Realtek RTL9210 / RTL9210B / RTL9220
      0x174C -> pid in listOf(0x2362, 0x2364, 0x2464)         // ASMedia ASM2362 / ASM2364 / ASM2464
      0x152D -> pid in listOf(0x0583, 0x0584, 0xA583)         // JMicron JMS583
      else -> false
    }
  }

  private fun probeUsbDrive(
    usbManager: UsbManager,
    device: UsbDevice,
    iface: UsbInterface,
    out: JSONObject
  ) {
    val endpoints = findBulkEndpoints(iface)
    if (endpoints == null) {
      out.put("error", "No USB bulk endpoints found")
      return
    }
    val (epIn, epOut) = endpoints

    val conn = try {
      usbManager.openDevice(device)
    } catch (_: Throwable) {
      null
    }
    if (conn == null) {
      out.put("error", "Could not open USB device")
      return
    }

    var claimed = false
    val probeNotes = mutableListOf<String>()
    var tag = 1
    fun nextTag(): Int = tag++

    try {
      claimed = conn.claimInterface(iface, true)
      if (!claimed) {
        out.put("error", "Could not claim USB storage interface")
        return
      }

      // Switch alternate setting explicitly to BOT (0x50) for UAS enclosures
      try {
        conn.setInterface(iface)
      } catch (_: Throwable) {
      }
      clearEndpointHalt(conn, epIn)
      clearEndpointHalt(conn, epOut)

      // 0. Clear initial UNIT ATTENTION (Power-On / Reset)
      val tur = sendBotScsi(conn, iface, epOut, epIn, nextTag(), ByteArray(6), 0)
      if (tur == null || tur.status != 0) {
        clearSense(conn, iface, epOut, epIn, nextTag())
      }

      // 1. SCSI INQUIRY (0x12, 36 bytes)
      val inqCdb = byteArrayOf(0x12, 0x00, 0x00, 0x00, 36, 0x00)
      val inqRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), inqCdb, 36)
      if (inqRes != null && inqRes.status == 0 && inqRes.data.size >= 36) {
        val vendor = String(inqRes.data, 8, 8, Charsets.US_ASCII).trim()
        val prod = String(inqRes.data, 16, 16, Charsets.US_ASCII).trim()
        val rev = String(inqRes.data, 32, 4, Charsets.US_ASCII).trim()
        if (vendor.isNotEmpty()) out.put("scsiVendor", vendor)
        if (prod.isNotEmpty()) out.put("scsiProduct", prod)
        if (rev.isNotEmpty()) out.put("scsiRev", rev)
        probeNotes.add("INQ:ok")
      } else {
        probeNotes.add("INQ:fail")
      }

      // 2. SCSI READ CAPACITY (10) -> fallback to (16) for >2TB drives
      val cap10Cdb = ByteArray(10).apply { this[0] = 0x25 }
      val cap10Res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cap10Cdb, 8)
      if (cap10Res != null && cap10Res.status == 0 && cap10Res.data.size >= 8) {
        val bb = ByteBuffer.wrap(cap10Res.data).order(ByteOrder.BIG_ENDIAN)
        val lastLba = bb.int.toLong() and 0xFFFFFFFFL
        val blockSize = bb.int.toLong() and 0xFFFFFFFFL
        if (blockSize > 0) out.put("blockSize", blockSize)
        if (lastLba == 0xFFFFFFFFL) {
          val cap16Cdb = ByteArray(16).apply {
            this[0] = 0x9E.toByte()
            this[1] = 0x10
            this[13] = 32
          }
          val cap16Res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cap16Cdb, 32)
          if (cap16Res != null && cap16Res.status == 0 && cap16Res.data.size >= 12) {
            val bb16 = ByteBuffer.wrap(cap16Res.data).order(ByteOrder.BIG_ENDIAN)
            val lastLba16 = bb16.long
            val blk16 = bb16.int.toLong() and 0xFFFFFFFFL
            if (lastLba16 > 0 && blk16 > 0) {
              out.put("capacityBytes", (lastLba16 + 1L) * blk16)
              out.put("blockSize", blk16)
            }
          }
        } else if (lastLba > 0 && blockSize > 0) {
          out.put("capacityBytes", (lastLba + 1L) * blockSize)
        }
        probeNotes.add("CAP:ok")
      }

      val vid = device.vendorId
      val pid = device.productId
      val likelyNvme = isKnownNvmeBridge(vid, pid)
      val cached = cachedProtocol[device.deviceId]

      // 3. Probe USB-to-NVMe bridges FIRST (Realtek 0xE4, ASMedia 0xE6, JMicron JMS583 0xA1)
      // If we already know the working protocol for this deviceId, try it first!
      val baseNvmeOrder = when (vid) {
        0x0BDA -> listOf("rtl", "asm", "jms")
        0x174C -> listOf("asm", "rtl", "jms")
        0x152D -> listOf("jms", "rtl", "asm")
        else -> listOf("rtl", "asm", "jms")
      }
      val nvmeOrder = when (cached) {
        "rtl", "asm", "jms" -> listOf(cached) + baseNvmeOrder.filter { it != cached }
        "sat16", "sat12" -> emptyList()
        else -> baseNvmeOrder
      }

      for (bridge in nvmeOrder) {
        if (out.has("nvme")) break
        when (bridge) {
          "rtl" -> {
            // Realtek RTL9210/RTL9210B/RTL9220: cdb[0]=0xE4, cdb[1..2]=le16(size), cdb[3]=opcode, cdb[4]=cdw10[7:0]
            val smartCdb = ByteArray(16).apply {
              this[0] = 0xE4.toByte()
              this[1] = 0x00 // 512 & 0xFF
              this[2] = 0x02 // (512 >> 8) & 0xFF
              this[3] = 0x02 // NVMe Get Log Page
              this[4] = 0x02 // LID 0x02 = SMART / Health Information
            }
            val smartRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), smartCdb, 512)
            if (smartRes != null && smartRes.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
            if (smartRes != null && smartRes.data.size == 512 && parseNvmeSmartLog(smartRes.data, out)) {
              cachedProtocol[device.deviceId] = "rtl"
              probeNotes.add("NVMe:rtl")
              // Also fetch NVMe Identify Controller (4096 bytes) for real SSD Model / Serial / Firmware!
              val idCdb = ByteArray(16).apply {
                this[0] = 0xE4.toByte()
                this[1] = 0x00 // 4096 & 0xFF
                this[2] = 0x10 // (4096 >> 8) & 0xFF
                this[3] = 0x06 // NVMe Identify
                this[4] = 0x01 // CNS = 0x01 (Identify Controller)
              }
              val idRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), idCdb, 4096)
              if (idRes != null && idRes.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
              if (idRes != null && idRes.data.size >= 512) {
                parseNvmeIdentify(idRes.data, out)
              }
            }
          }

          "asm" -> {
            // ASMedia ASM2362/ASM2364/ASM2464: cdb[0]=0xE6, cdb[1]=opcode, cdb[3]=cdw10[7:0], cdb[6..7]=be16(cdw10_hi)
            val smartCdb = ByteArray(16).apply {
              this[0] = 0xE6.toByte()
              this[1] = 0x02 // NVMe Get Log Page
              this[3] = 0x02 // LID 0x02 = SMART / Health
              this[6] = 0x00 // NUMDL high byte
              this[7] = 0x7F // NUMDL low byte (127 = (512/4) - 1)
            }
            val smartRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), smartCdb, 512)
            if (smartRes != null && smartRes.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
            if (smartRes != null && smartRes.data.size == 512 && parseNvmeSmartLog(smartRes.data, out)) {
              cachedProtocol[device.deviceId] = "asm"
              probeNotes.add("NVMe:asm")
              val idCdb = ByteArray(16).apply {
                this[0] = 0xE6.toByte()
                this[1] = 0x06 // NVMe Identify
                this[3] = 0x01 // CNS = 0x01 (Identify Controller)
              }
              val idRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), idCdb, 4096)
              if (idRes != null && idRes.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
              if (idRes != null && idRes.data.size >= 512) {
                parseNvmeIdentify(idRes.data, out)
              }
            }
          }

          "jms" -> {
            // JMicron JMS583 NVMe pass-through (only probe on JMicron VID or known NVMe bridge so we don't confuse SAT-12 SATA bridges)
            if (vid == 0x152D || likelyNvme) {
              val smartLog = sendJMicronNvme(conn, iface, epOut, epIn, ::nextTag, 0x02, 0xFFFFFFFF.toInt(), 0x007F0002, 512)
              if (smartLog != null && smartLog.size == 512 && parseNvmeSmartLog(smartLog, out)) {
                cachedProtocol[device.deviceId] = "jms"
                probeNotes.add("NVMe:jms")
                val idBuf = sendJMicronNvme(conn, iface, epOut, epIn, ::nextTag, 0x06, 0, 0x01, 4096)
                if (idBuf != null && idBuf.size >= 512) {
                  parseNvmeIdentify(idBuf, out)
                }
              }
            }
          }
        }
      }

      // 4. If NOT an NVMe drive, probe ATA IDENTIFY + SMART via SAT-16 (0x85) and SAT-12 (0xA1)
      if (!out.has("nvme")) {
        val ident16 = byteArrayOf(
          0x85.toByte(), 0x08, 0x0E,
          0x00, 0x00, 0x00, 0x01,
          0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
          0x00, 0xEC.toByte(), 0x00
        )
        val ident12 = byteArrayOf(
          0xA1.toByte(), 0x08, 0x0E,
          0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
          0xEC.toByte(), 0x00, 0x00
        )

        var satMode = ""
        var identBuf: ByteArray? = null
        val id16Res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), ident16, 512)
        if (id16Res != null && id16Res.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
        if (id16Res != null && id16Res.data.size == 512 && isPlausibleIdentify(id16Res.data)) {
          identBuf = id16Res.data
          satMode = "sat16"
        } else {
          val id12Res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), ident12, 512)
          if (id12Res != null && id12Res.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
          if (id12Res != null && id12Res.data.size == 512 && isPlausibleIdentify(id12Res.data)) {
            identBuf = id12Res.data
            satMode = "sat12"
          }
        }

        if (identBuf != null) {
          val ataModel = readAtaString(identBuf, 27, 20)
          val ataSerial = readAtaString(identBuf, 10, 10)
          val ataFw = readAtaString(identBuf, 23, 4)
          val rpm = readLe16(identBuf, 217 * 2)
          if (ataModel.isNotEmpty()) out.put("ataModel", ataModel)
          if (ataSerial.isNotEmpty()) out.put("ataSerial", ataSerial)
          if (ataFw.isNotEmpty()) out.put("ataFirmware", ataFw)
          if (rpm == 1) {
            out.put("isSsd", true)
            out.put("rotationRate", 0)
          } else if (rpm in 4200..15000) {
            out.put("isSsd", false)
            out.put("rotationRate", rpm)
          }
          out.put("satSupported", true)
          probeNotes.add("ID:$satMode")
        }

        val smart16 = byteArrayOf(
          0x85.toByte(), 0x08, 0x0E,
          0x00, 0xD0.toByte(),
          0x00, 0x01,
          0x00, 0x00,
          0x00, 0x4F,
          0x00, 0xC2.toByte(),
          0x00, 0xB0.toByte(), 0x00
        )
        val smart12 = byteArrayOf(
          0xA1.toByte(), 0x08, 0x0E,
          0xD0.toByte(), 0x01, 0x00, 0x4F, 0xC2.toByte(), 0x00,
          0xB0.toByte(), 0x00, 0x00
        )
        val smartOrder = if (satMode == "sat12") listOf("sat12" to smart12, "sat16" to smart16)
        else listOf("sat16" to smart16, "sat12" to smart12)

        for ((label, cdb) in smartOrder) {
          val res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cdb, 512)
          if (res != null && res.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
          if (res != null && res.data.size == 512 && isPlausibleSmartPage(res.data)) {
            parseSmartTable(res.data, out)
            cachedProtocol[device.deviceId] = label
            out.put("satSupported", true)
            probeNotes.add("SMART:$label")
            break
          }
        }
      }

      // 5. If this is a known NVMe bridge chip, always mark as SSD even if firmware blocked SMART
      if (likelyNvme && !out.has("isSsd")) {
        out.put("isSsd", true)
        out.put("rotationRate", 0)
      }

      // 6. Standard SCSI LOG SENSE Temperature Page (0x4D, page 0x0D) fallback
      if (!out.has("temperature")) {
        val logSenseCdb = byteArrayOf(
          0x4D, 0x00, 0x4D, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00
        )
        val logRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), logSenseCdb, 32)
        if (logRes != null && logRes.status == 0 && logRes.data.size >= 10 && (logRes.data[0].toInt() and 0x3F) == 0x0D) {
          val tempByte = logRes.data[9].toInt() and 0xFF
          if (tempByte in 1..110) {
            out.put("temperature", tempByte.toDouble())
            probeNotes.add("TEMP:scsi")
          }
        }
      }

      if (probeNotes.isNotEmpty()) {
        out.put("probeInfo", probeNotes.joinToString(", "))
      }
    } catch (t: Throwable) {
      out.put("error", "USB read error: ${t.message ?: t.javaClass.simpleName}")
    } finally {
      if (claimed) {
        try {
          conn.releaseInterface(iface)
        } catch (_: Throwable) {
        }
      }
      try {
        conn.close()
      } catch (_: Throwable) {
      }
    }
  }

  private fun sendJMicronNvme(
    conn: UsbDeviceConnection,
    iface: UsbInterface,
    epOut: UsbEndpoint,
    epIn: UsbEndpoint,
    nextTag: () -> Int,
    opcode: Int,
    nsid: Int,
    cdw10: Int,
    respLen: Int
  ): ByteArray? {
    val payload = ByteArray(512)
    payload[0] = 'N'.code.toByte()
    payload[1] = 'V'.code.toByte()
    payload[2] = 'M'.code.toByte()
    payload[3] = 'E'.code.toByte()
    payload[8] = opcode.toByte()
    // NSID little-endian at bytes 12..15
    payload[12] = (nsid and 0xFF).toByte()
    payload[13] = ((nsid ushr 8) and 0xFF).toByte()
    payload[14] = ((nsid ushr 16) and 0xFF).toByte()
    payload[15] = ((nsid ushr 24) and 0xFF).toByte()
    // CDW10 little-endian at bytes 48..51
    payload[48] = (cdw10 and 0xFF).toByte()
    payload[49] = ((cdw10 ushr 8) and 0xFF).toByte()
    payload[50] = ((cdw10 ushr 16) and 0xFF).toByte()
    payload[51] = ((cdw10 ushr 24) and 0xFF).toByte()

    val outCdb = ByteArray(12).apply {
      this[0] = 0xA1.toByte()
      this[1] = 0x80.toByte() // Admin cmd write
      this[3] = 0x00
      this[4] = 0x02 // 512 bytes big-endian 24-bit
      this[5] = 0x00
    }
    val outRes = sendBotScsiOut(conn, iface, epOut, epIn, nextTag(), outCdb, payload)
    if (outRes == null || outRes.status != 0) {
      clearSense(conn, iface, epOut, epIn, nextTag())
      return null
    }

    val inCdb = ByteArray(12).apply {
      this[0] = 0xA1.toByte()
      this[1] = 0x82.toByte() // Admin data read
      this[3] = ((respLen ushr 16) and 0xFF).toByte()
      this[4] = ((respLen ushr 8) and 0xFF).toByte()
      this[5] = (respLen and 0xFF).toByte()
    }
    val inRes = sendBotScsi(conn, iface, epOut, epIn, nextTag(), inCdb, respLen)
    if (inRes != null && inRes.status != 0) {
      clearSense(conn, iface, epOut, epIn, nextTag())
    }
    return if (inRes != null && inRes.data.size == respLen) inRes.data else null
  }

  private fun parseNvmeIdentify(buf: ByteArray, out: JSONObject) {
    // NVMe Identify Controller structure:
    // bytes 4..23 (20B): Serial Number (ASCII)
    // bytes 24..63 (40B): Model Number (ASCII)
    // bytes 64..71 (8B): Firmware Revision (ASCII)
    val serial = readAsciiTrim(buf, 4, 20)
    val model = readAsciiTrim(buf, 24, 40)
    val fw = readAsciiTrim(buf, 64, 8)
    if (model.length >= 3) out.put("ataModel", model)
    if (serial.length >= 3) out.put("ataSerial", serial)
    if (fw.isNotEmpty()) out.put("ataFirmware", fw)
  }

  private fun readAsciiTrim(buf: ByteArray, offset: Int, len: Int): String {
    if (offset + len > buf.size) return ""
    val sb = StringBuilder(len)
    for (i in offset until offset + len) {
      val b = buf[i].toInt() and 0xFF
      if (b in 32..126) sb.append(b.toChar())
    }
    return sb.toString().trim().replace(Regex("\\s+"), " ")
  }

  private fun clearSense(
    conn: UsbDeviceConnection,
    iface: UsbInterface,
    epOut: UsbEndpoint,
    epIn: UsbEndpoint,
    tag: Int
  ) {
    val senseCdb = byteArrayOf(0x03, 0x00, 0x00, 0x00, 18, 0x00)
    sendBotScsi(conn, iface, epOut, epIn, tag, senseCdb, 18)
  }

  private fun sendBotScsi(
    conn: UsbDeviceConnection,
    iface: UsbInterface,
    epOut: UsbEndpoint,
    epIn: UsbEndpoint,
    tag: Int,
    cdb: ByteArray,
    dataLen: Int
  ): BotResult? {
    val cbw = ByteBuffer.allocate(31).order(ByteOrder.LITTLE_ENDIAN)
    cbw.putInt(0x43425355) // 'USBC'
    cbw.putInt(tag)
    cbw.putInt(dataLen)
    cbw.put(if (dataLen > 0) 0x80.toByte() else 0x00.toByte())
    cbw.put(0x00) // LUN 0
    cbw.put(cdb.size.toByte())
    cbw.put(cdb)

    var sent = conn.bulkTransfer(epOut, cbw.array(), 31, 600)
    if (sent != 31) {
      clearEndpointHalt(conn, epOut)
      sent = conn.bulkTransfer(epOut, cbw.array(), 31, 600)
      if (sent != 31) {
        botMassStorageReset(conn, iface, epOut, epIn)
        return null
      }
    }

    val dataBuf = ByteArray(dataLen)
    var readBytes = 0
    if (dataLen > 0) {
      readBytes = conn.bulkTransfer(epIn, dataBuf, dataLen, 900)
      if (readBytes < 0) {
        clearEndpointHalt(conn, epIn)
        readBytes = 0
      }
    }

    val csw = ByteArray(13)
    var cswRead = conn.bulkTransfer(epIn, csw, 13, 600)
    if (cswRead != 13) {
      clearEndpointHalt(conn, epIn)
      cswRead = conn.bulkTransfer(epIn, csw, 13, 600)
      if (cswRead != 13) {
        botMassStorageReset(conn, iface, epOut, epIn)
        return null
      }
    }

    val cswBb = ByteBuffer.wrap(csw).order(ByteOrder.LITTLE_ENDIAN)
    val sig = cswBb.int
    val cswTag = cswBb.int
    cswBb.int // residue
    val status = cswBb.get().toInt() and 0xFF
    if (sig != 0x53425355 || cswTag != tag || status == 2) {
      botMassStorageReset(conn, iface, epOut, epIn)
      return null
    }
    val payload = if (readBytes == dataLen) dataBuf else dataBuf.copyOf(readBytes.coerceAtLeast(0))
    return BotResult(payload, status)
  }

  private fun sendBotScsiOut(
    conn: UsbDeviceConnection,
    iface: UsbInterface,
    epOut: UsbEndpoint,
    epIn: UsbEndpoint,
    tag: Int,
    cdb: ByteArray,
    payload: ByteArray
  ): BotResult? {
    val cbw = ByteBuffer.allocate(31).order(ByteOrder.LITTLE_ENDIAN)
    cbw.putInt(0x43425355)
    cbw.putInt(tag)
    cbw.putInt(payload.size)
    cbw.put(0x00.toByte()) // Data-Out
    cbw.put(0x00)
    cbw.put(cdb.size.toByte())
    cbw.put(cdb)

    if (conn.bulkTransfer(epOut, cbw.array(), 31, 1500) != 31) {
      botMassStorageReset(conn, iface, epOut, epIn)
      return null
    }
    if (conn.bulkTransfer(epOut, payload, payload.size, 2000) != payload.size) {
      clearEndpointHalt(conn, epOut)
    }

    val csw = ByteArray(13)
    var cswRead = conn.bulkTransfer(epIn, csw, 13, 1500)
    if (cswRead != 13) {
      clearEndpointHalt(conn, epIn)
      cswRead = conn.bulkTransfer(epIn, csw, 13, 1500)
      if (cswRead != 13) {
        botMassStorageReset(conn, iface, epOut, epIn)
        return null
      }
    }
    val cswBb = ByteBuffer.wrap(csw).order(ByteOrder.LITTLE_ENDIAN)
    val sig = cswBb.int
    val cswTag = cswBb.int
    cswBb.int
    val status = cswBb.get().toInt() and 0xFF
    if (sig != 0x53425355 || cswTag != tag || status == 2) {
      botMassStorageReset(conn, iface, epOut, epIn)
      return null
    }
    return BotResult(ByteArray(0), status)
  }

  private fun isPlausibleIdentify(buf: ByteArray): Boolean {
    val model = readAtaString(buf, 27, 20)
    return model.length >= 3 && model.any { it.isLetterOrDigit() }
  }

  private fun isPlausibleSmartPage(buf: ByteArray): Boolean {
    var validEntries = 0
    for (i in 0 until 30) {
      val off = 2 + i * 12
      val id = buf[off].toInt() and 0xFF
      if (id == 0) continue
      val value = buf[off + 3].toInt() and 0xFF
      val worst = buf[off + 4].toInt() and 0xFF
      if (value in 1..253 && worst in 1..253) {
        validEntries++
      }
    }
    return validEntries >= 2
  }

  private fun readLe16(buf: ByteArray, offset: Int): Int {
    return (buf[offset].toInt() and 0xFF) or ((buf[offset + 1].toInt() and 0xFF) shl 8)
  }

  private fun readLe64(buf: ByteArray, offset: Int): Long {
    var v = 0L
    for (i in 0 until 8) {
      v = v or ((buf[offset + i].toLong() and 0xFFL) shl (8 * i))
    }
    return v
  }

  private fun readAtaString(buf: ByteArray, wordOffset: Int, wordCount: Int): String {
    val chars = CharArray(wordCount * 2)
    for (i in 0 until wordCount) {
      val off = (wordOffset + i) * 2
      val hi = buf[off + 1].toInt() and 0xFF
      val lo = buf[off].toInt() and 0xFF
      chars[i * 2] = if (hi in 32..126) hi.toChar() else ' '
      chars[i * 2 + 1] = if (lo in 32..126) lo.toChar() else ' '
    }
    return String(chars).trim().replace(Regex("\\s+"), " ")
  }

  private fun parseNvmeSmartLog(buf: ByteArray, out: JSONObject): Boolean {
    val critWarn = buf[0].toInt() and 0xFF
    val tempKelvin = readLe16(buf, 1)
    val tempC = if (tempKelvin in 240..400) tempKelvin - 273.15 else null
    val availSpare = buf[3].toInt() and 0xFF
    val pctUsed = buf[5].toInt() and 0xFF
    val dataRead = readLe64(buf, 32)
    val dataWritten = readLe64(buf, 48)
    val powerCycles = readLe64(buf, 112)
    val powerOnHours = readLe64(buf, 128)
    val mediaErrors = readLe64(buf, 160)

    if (tempC == null || availSpare > 100 || pctUsed > 200) {
      return false
    }

    val nvme = JSONObject().apply {
      put("criticalWarning", critWarn)
      put("temperature", tempC)
      put("percentageUsed", pctUsed.toDouble())
      put("availableSpare", availSpare.toDouble())
      put("dataUnitsRead", dataRead)
      put("dataUnitsWritten", dataWritten)
      put("powerCycles", powerCycles)
      put("mediaErrors", mediaErrors)
    }
    out.put("nvme", nvme)
    out.put("isSsd", true)
    out.put("rotationRate", 0)
    out.put("smartPassed", critWarn == 0)
    out.put("temperature", tempC)
    if (powerOnHours > 0) out.put("powerOnHours", powerOnHours)
    if (powerCycles > 0) out.put("powerCycles", powerCycles)
    return true
  }

  private fun parseSmartTable(buf: ByteArray, out: JSONObject) {
    val attrs = JSONArray()
    var tempC: Double? = null
    var powerOnHours: Long? = null
    var powerCycles: Long? = null

    for (i in 0 until 30) {
      val off = 2 + i * 12
      val id = buf[off].toInt() and 0xFF
      if (id == 0) continue

      val value = buf[off + 3].toInt() and 0xFF
      val worst = buf[off + 4].toInt() and 0xFF
      var raw = 0L
      for (b in 0 until 6) {
        raw = raw or ((buf[off + 5 + b].toLong() and 0xFFL) shl (8 * b))
      }

      val name = SMART_NAMES[id] ?: "Attribute_$id"
      val rawStr = when (id) {
        190, 194 -> {
          val t = (raw and 0xFFL).toInt()
          if (t in 1..110) {
            tempC = t.toDouble()
            "$t °C"
          } else {
            raw.toString()
          }
        }
        9 -> {
          val h = raw and 0xFFFFFFFFL
          powerOnHours = h
          "$h hrs"
        }
        12 -> {
          powerCycles = raw
          raw.toString()
        }
        else -> raw.toString()
      }

      attrs.put(JSONObject().apply {
        put("id", id)
        put("name", name)
        put("value", value)
        put("worst", worst)
        put("rawValue", raw)
        put("rawString", rawStr)
      })
    }

    if (attrs.length() > 0) {
      out.put("smartAttributes", attrs)
      out.put("smartPassed", true)
    }
    if (tempC != null) out.put("temperature", tempC)
    if (powerOnHours != null) out.put("powerOnHours", powerOnHours)
    if (powerCycles != null) out.put("powerCycles", powerCycles)
  }

  /**
   * Executes a hardware self-test on a USB OTG drive without root:
   * - NVMe enclosures: Admin Opcode 0x14 (Device Self-Test: 1=short, 2=extended, 0xF=abort)
   * - SATA enclosures: SAT-16 / SAT-12 SMART EXECUTE OFF-LINE IMMEDIATE (0xB0 / 0xD4)
   */
  @JvmStatic
  fun runSelfTest(context: Context, deviceName: String, kind: String): String {
    val usbManager = context.getSystemService(Context.USB_SERVICE) as? UsbManager
      ?: return "ERR:USB service unavailable"

    val device = usbManager.deviceList?.values?.firstOrNull { it.deviceName == deviceName }
      ?: return "ERR:USB device $deviceName not connected"

    val iface = findMassStorageInterface(device)
      ?: return "ERR:No USB Mass Storage interface found"

    if (!usbManager.hasPermission(device)) {
      requestPermissionOnce(context, usbManager, device)
      return "ERR:USB permission required — tap Allow on the prompt and try again"
    }

    val endpoints = findBulkEndpoints(iface)
      ?: return "ERR:No USB bulk endpoints found"
    val (epIn, epOut) = endpoints

    val conn = try {
      usbManager.openDevice(device)
    } catch (_: Throwable) {
      null
    } ?: return "ERR:Could not open USB device"

    var claimed = false
    var tag = 100
    fun nextTag(): Int = tag++

    try {
      claimed = conn.claimInterface(iface, true)
      if (!claimed) return "ERR:Could not claim USB interface"

      try {
        conn.setInterface(iface)
      } catch (_: Throwable) {
      }
      clearEndpointHalt(conn, epIn)
      clearEndpointHalt(conn, epOut)

      val proto = cachedProtocol[device.deviceId] ?: ""

      // 1. NVMe Self-Test (Admin Opcode 0x14: STC 1=short, 2=extended, 0xF=abort)
      if (proto in listOf("rtl", "asm", "jms") || isKnownNvmeBridge(device.vendorId, device.productId)) {
        val stc = when (kind) {
          "short" -> 0x01
          "long" -> 0x02
          "abort" -> 0x0F
          else -> return "ERR:NVMe drives only support short, extended (long), and abort self-tests"
        }

        val ok: Boolean = when (proto.ifEmpty {
          when (device.vendorId) {
            0x0BDA -> "rtl"
            0x174C -> "asm"
            0x152D -> "jms"
            else -> "rtl"
          }
        }) {
          "jms" -> {
            // JMicron JMS583: 1-phase admin command write (no data-in)
            val payload = ByteArray(512).apply {
              this[0] = 'N'.code.toByte()
              this[1] = 'V'.code.toByte()
              this[2] = 'M'.code.toByte()
              this[3] = 'E'.code.toByte()
              this[8] = 0x14 // Device Self-Test
              this[12] = 0xFF.toByte()
              this[13] = 0xFF.toByte()
              this[14] = 0xFF.toByte()
              this[15] = 0xFF.toByte()
              this[48] = stc.toByte() // CDW10 = STC
            }
            val outCdb = ByteArray(12).apply {
              this[0] = 0xA1.toByte()
              this[1] = 0x80.toByte()
              this[4] = 0x02 // 512 bytes
            }
            val res = sendBotScsiOut(conn, iface, epOut, epIn, nextTag(), outCdb, payload)
            res != null && res.status == 0
          }
          "rtl" -> {
            // Realtek RTL9210: cdb[0]=0xE4, size=0, opcode=0x14, cdw10=STC
            val cdb = ByteArray(16).apply {
              this[0] = 0xE4.toByte()
              this[3] = 0x14
              this[4] = stc.toByte()
            }
            val res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cdb, 0)
            res != null && res.status == 0
          }
          "asm" -> {
            // ASMedia ASM2362: cdb[0]=0xE6, opcode=0x14, cdw10=STC
            val cdb = ByteArray(16).apply {
              this[0] = 0xE6.toByte()
              this[1] = 0x14
              this[3] = stc.toByte()
            }
            val res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cdb, 0)
            res != null && res.status == 0
          }
          else -> false
        }

        return if (ok) {
          if (kind == "abort") {
            "OK:NVMe device self-test aborted."
          } else {
            "OK:NVMe $kind self-test started on drive controller."
          }
        } else {
          "ERR:This USB-NVMe bridge firmware (${proto.ifEmpty { "USB" }}) blocks NVMe Device Self-Test (opcode 0x14) over USB. SMART health monitoring works normally."
        }
      }

      // 2. SATA Self-Test via SAT-16 / SAT-12 (SMART EXECUTE OFF-LINE IMMEDIATE: cmd=0xB0, feat=0xD4)
      val subcmd = when (kind) {
        "short" -> 0x01
        "long" -> 0x02
        "conveyance" -> 0x03
        "offline" -> 0x00
        "abort" -> 0x7F
        else -> return "ERR:Unknown test kind: $kind"
      }

      // Non-data ATA PASS-THROUGH (16): protocol=3 (Non-data) -> (3<<1)=0x06, flags=0x20 (CK_COND=1)
      val cdb16 = byteArrayOf(
        0x85.toByte(), 0x06, 0x20,
        0x00, 0xD4.toByte(),     // feature = 0xD4
        0x00, 0x00,              // sector count = 0
        0x00, subcmd.toByte(),   // lba low = self-test subcommand
        0x00, 0x4F,              // lba mid = 0x4F
        0x00, 0xC2.toByte(),     // lba high = 0xC2
        0x00, 0xB0.toByte(), 0x00
      )
      val cdb12 = byteArrayOf(
        0xA1.toByte(), 0x06, 0x20,
        0xD4.toByte(), 0x00, subcmd.toByte(), 0x4F, 0xC2.toByte(), 0x00,
        0xB0.toByte(), 0x00, 0x00
      )

      val tryOrder = if (proto == "sat12") listOf(cdb12, cdb16) else listOf(cdb16, cdb12)
      for (cdb in tryOrder) {
        val res = sendBotScsi(conn, iface, epOut, epIn, nextTag(), cdb, 0)
        if (res != null && res.status != 0) clearSense(conn, iface, epOut, epIn, nextTag())
        if (res != null && (res.status == 0 || res.status == 1)) {
          return if (kind == "abort") {
            "OK:SMART self-test aborted."
          } else {
            "OK:SMART $kind self-test started in background on USB drive."
          }
        }
      }

      return "ERR:USB bridge did not accept SMART self-test pass-through command."
    } catch (t: Throwable) {
      return "ERR:USB self-test error: ${t.message ?: t.javaClass.simpleName}"
    } finally {
      if (claimed) {
        try {
          conn.releaseInterface(iface)
        } catch (_: Throwable) {
        }
      }
      try {
        conn.close()
      } catch (_: Throwable) {
      }
    }
  }
}
