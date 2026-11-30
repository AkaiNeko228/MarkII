package com.akaineko.markii

import android.app.admin.DeviceAdminReceiver

/**
 * Device admin used for one thing only: Android's "disable camera" policy
 * (Ajustes > Câmera). It asks for no other policy (res/xml/device_admin.xml).
 */
class CameraAdmin : DeviceAdminReceiver()
