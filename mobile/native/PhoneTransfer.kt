package us.spillerstech.tuldmi

import android.Manifest
import android.app.Dialog
import android.content.pm.PackageManager
import android.widget.LinearLayout
import android.widget.TextView
import android.view.WindowManager
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeCallback
import com.journeyapps.barcodescanner.DecoratedBarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory
import org.json.JSONObject

internal object PhoneTransfer {
    external fun send(code: String, visit: String): String
}

internal fun MainActivity.scanDesktopCode(onScan: (String) -> Unit): Dialog {
    check(checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED)
    val scanner = DecoratedBarcodeView(this)
    scanner.barcodeView.decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
    scanner.setStatusText("Scan the pairing code in tuldMi on your desktop")
    val cancel = TextView(this).apply {
        text = "Cancel"
        textSize = 18f
        setPadding(32, 32, 32, 32)
    }
    val content = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        addView(scanner, LinearLayout.LayoutParams(-1, 0, 1f))
        addView(cancel, LinearLayout.LayoutParams(-1, -2))
    }
    val dialog = Dialog(this).apply {
        setContentView(content)
        setOnDismissListener { scanner.pause() }
    }
    cancel.setOnClickListener { dialog.dismiss() }
    scanner.decodeSingle(BarcodeCallback { result ->
        dialog.dismiss()
        result?.text?.let(onScan)
    })
    dialog.show()
    dialog.window?.apply {
        addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        setLayout(-1, -1)
    }
    scanner.resume()
    return dialog
}

internal fun transferMessage(result: String): String {
    val receipt = JSONObject(result)
    return when {
        receipt.optBoolean("alreadyReceived") && receipt.optInt("clips") == 0 ->
            "The desktop received this visit previously. Its clips have since been deleted."
        receipt.optBoolean("alreadyReceived") -> "This visit is already on your desktop."
        else -> "Visit sent to your desktop."
    }
}
