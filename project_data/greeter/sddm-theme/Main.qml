import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import SddmComponents 2.0 as Sddm

// Login form built from standard controls, with SDDM's translated labels.
Rectangle {
    id: root
    color: "black"

    Sddm.TextConstants { id: textConstants }

    // Send the form to SDDM and wait for its answer.
    function submit() {
        failure.text = ""
        sddm.login(userField.text, passwordField.text, sessionBox.currentIndex)
    }

    // Report a rejected password and return to its field.
    Connections {
        target: sddm
        function onLoginFailed() {
            failure.text = textConstants.loginFailed
            passwordField.clear()
            retry.forceActiveFocus()
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(root.width * 0.8, 640)
        spacing: 16

        Label { text: textConstants.userName; color: "white"; font.pixelSize: 28 }
        TextField {
            id: userField
            Layout.fillWidth: true
            font.pixelSize: 28
            text: userModel.lastUser
            Accessible.name: textConstants.userName
            onAccepted: passwordField.forceActiveFocus()
        }

        Label { text: textConstants.password; color: "white"; font.pixelSize: 28 }
        TextField {
            id: passwordField
            Layout.fillWidth: true
            font.pixelSize: 28
            echoMode: TextInput.Password
            Accessible.name: textConstants.password
            Accessible.passwordEdit: true
            onAccepted: root.submit()
        }

        Label { text: textConstants.session; color: "white"; font.pixelSize: 28 }
        ComboBox {
            id: sessionBox
            Layout.fillWidth: true
            font.pixelSize: 28
            model: sessionModel
            textRole: "name"
            currentIndex: sessionModel.lastIndex
            Accessible.name: textConstants.session
        }

        Button {
            Layout.fillWidth: true
            font.pixelSize: 28
            text: textConstants.login
            onClicked: root.submit()
        }

        // Focus lands here after a failure so the message is announced.
        Button {
            id: retry
            Layout.fillWidth: true
            font.pixelSize: 28
            visible: failure.text !== ""
            text: failure.text
            onClicked: passwordField.forceActiveFocus()
        }
        Label { id: failure; visible: false }

        RowLayout {
            Button {
                font.pixelSize: 22
                text: textConstants.reboot
                visible: sddm.canReboot
                onClicked: sddm.reboot()
            }
            Button {
                font.pixelSize: 22
                text: textConstants.shutdown
                visible: sddm.canPowerOff
                onClicked: sddm.powerOff()
            }
        }
    }

    // Start on the first field that still needs input.
    Component.onCompleted: (userField.text === "" ? userField : passwordField).forceActiveFocus()
}
