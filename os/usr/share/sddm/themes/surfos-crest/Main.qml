// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick 2.15
import SddmComponents 2.0

Rectangle {
    id: root
    width: 1280
    height: 720
    color: "#0e4e56"

    Image {
        anchors.fill: parent
        source: "/usr/share/wallpapers/SurfOSCrest/contents/images/1280x720.png"
        fillMode: Image.PreserveAspectCrop
    }

    Rectangle {
        anchors.centerIn: parent
        width: 420
        height: 280
        radius: 6
        color: "#f6f0e2"
        border.color: "#d4654a"
        border.width: 2

        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            y: 24
            text: "SurfOS"
            color: "#0e4e56"
            font.pixelSize: 36
            font.family: "Noto Sans"
        }

        TextBox {
            id: nameField
            anchors.horizontalCenter: parent.horizontalCenter
            y: 90
            width: 320
            height: 36
            text: userModel.lastUser
            font.pixelSize: 16
            KeyNavigation.tab: passwordField
        }

        PasswordBox {
            id: passwordField
            anchors.horizontalCenter: parent.horizontalCenter
            y: 140
            width: 320
            height: 36
            font.pixelSize: 16
            KeyNavigation.backtab: nameField
            Keys.onPressed: function (event) {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    sddm.login(nameField.text, passwordField.text, session.index)
                }
            }
        }

        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            y: 200
            width: 160
            height: 40
            text: "Sign in"
            onClicked: sddm.login(nameField.text, passwordField.text, session.index)
        }
    }

    Component.onCompleted: {
        nameField.forceActiveFocus()
    }
}
